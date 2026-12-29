//! Division numbers are independent of document-wide node IDs and auto-labels.
use super::*;

#[derive(Default)]
pub(super) struct Book<'a> {
    division: String,
    statements: BTreeMap<(String, String, String), usize>,
    section: [usize; 3],
    entries: BTreeMap<String, Term<'a>>,
}

struct Term<'a> {
    display: &'a str,
    targets: BTreeMap<&'a str, Range<usize>>,
}

fn letters(mut n: usize) -> String {
    let mut s = String::new();
    while n > 0 {
        n -= 1;
        s.insert(0, (b'A' + (n % 26) as u8) as char);
        n /= 26;
    }
    s
}

impl<'a> Book<'a> {
    pub(super) fn statement(&mut self, args: &mut Args<'a>, b: &mut Block) -> Result<String> {
        typography(b, args, true)?;
        let mut field = |key: &str| -> Result<Option<&str>> {
            let value = args.quoted(key)?;
            if value.is_some_and(|v| {
                v.trim().is_empty() || v.len() > 256 || v.contains(char::is_control)
            }) {
                return Err(format!("expected a short single-line theorem {key}"));
            }
            Ok(value)
        };
        let name = field("name")?.unwrap_or("Theorem");
        let title = field("title")?;
        let tag = field("tag")?;
        let counter = args.identifier("counter")?.unwrap_or(name);
        let numbering = args.take("numbering", "document");
        let (scope, kind) = match numbering {
            "document" => (String::new(), StatementNumbering::Document),
            "section" if self.section[0] > 0 => (
                format!(
                    "{}{}{}.",
                    self.division,
                    if self.division.is_empty() { "" } else { "." },
                    self.section[0]
                ),
                StatementNumbering::Section,
            ),
            "division" if !self.division.is_empty() => {
                (format!("{}.", self.division), StatementNumbering::Division)
            }
            "section" | "division" => {
                return Err("theorem numbering requires a preceding section or division".into());
            }
            "off" if tag.is_none() => (String::new(), StatementNumbering::Off),
            "off" => return Err("an unnumbered theorem cannot have a tag".into()),
            _ => return Err("expected numbering: document, section, division or off".into()),
        };
        b.statement = Some(Box::new(Statement {
            name: name.into(),
            title: title.map(str::to_owned),
            tag: tag.map(str::to_owned),
            counter: counter.into(),
            numbering: kind,
        }));
        let mut label = name.to_owned();
        if kind != StatementNumbering::Off {
            let n = self
                .statements
                .entry((counter.into(), numbering.into(), scope.clone()))
                .or_default();
            *n += 1;
            label.push(' ');
            label.push_str(&tag.map_or_else(|| format!("{scope}{n}"), str::to_owned));
        }
        b.text = label.replace(' ', " ");
        if let Some(t) = title {
            b.text.push_str(&format!(" ({t})"))
        }
        b.text.push_str(". ");
        Ok(label)
    }
    pub(super) fn heading(&mut self, name: &str, n: usize) -> Result<(String, String)> {
        let depth = match name {
            "chapter" | "appendix" => {
                self.section = [0; 3];
                let kind = if name == "chapter" {
                    self.division = n.to_string();
                    "Chapter"
                } else {
                    self.division = letters(n);
                    "Appendix"
                };
                let label = format!("{kind} {}", self.division);
                return Ok((format!("{label} "), label));
            }
            "subsubsection" if self.section[1] == 0 => {
                return Err(
                    "@subsubsection requires a preceding @subsection in this section. Put ## Subheading before ### Detail".into(),
                );
            }
            "subsection" if self.section[0] == 0 => {
                return Err("@subsection requires a preceding @section. Start with # Heading before ## Subheading".into());
            }
            "subsubsection" => 2,
            "subsection" => 1,
            _ => 0,
        };
        self.section[depth] += 1;
        self.section[depth + 1..].fill(0);
        let mut number = self.division.clone();
        for part in &self.section[..=depth] {
            if !number.is_empty() {
                number.push('.');
            }
            number.push_str(&part.to_string());
        }
        Ok((format!("{number} "), format!("Section {number}")))
    }

    pub(super) fn entry(&mut self, mut args: Args<'a>, n: usize, span: Range<usize>) -> Result<()> {
        if n > MAX_BLOCKS {
            return Err("too many index entries (maximum 32768)".into());
        }
        let display = quoted(args.required()?)?;
        if display.trim().is_empty() || display.len() > 256 || display.contains(char::is_control) {
            return Err("expected a single-line index term of 1 to 256 bytes".into());
        }
        let display = display.trim();
        let target = label_key(
            args.options
                .remove("target")
                .ok_or("@entry requires a target")?,
        )?;
        args.finish()?;
        self.entries
            .entry(display.to_lowercase())
            .or_insert_with(|| Term {
                display,
                targets: BTreeMap::new(),
            })
            .targets
            .entry(target)
            .or_insert(span);
        Ok(())
    }

    pub(super) fn unplaced(&self) -> Option<usize> {
        self.entries
            .values()
            .flat_map(|t| t.targets.values())
            .map(|span| span.start)
            .min()
    }
}

impl Parser<'_> {
    pub(super) fn index(&mut self, offset: usize, line: usize) -> Result<()> {
        let entries = std::mem::take(&mut self.book.entries);
        if entries.is_empty() {
            return Err("@index requires at least one preceding @entry".into());
        }
        if self.paper.blocks.len() + 1 + entries.len() > MAX_BLOCKS {
            return Err("too many blocks including index entries (maximum 32768)".into());
        }
        let heading = Block {
            kind: "index".into(),
            prefix: "Index".into(),
            text: "Index".into(),
            id: "index-1".into(),
            node: NodeId(self.paper.blocks.len() + 1),
            span: offset..offset + "@index".len(),
            line: Some(line),
            ..Block::default()
        };
        self.paper.blocks.push(heading);
        self.bodies.push("");
        for (i, term) in entries.into_values().enumerate() {
            let mut refs = Vec::with_capacity(term.targets.len());
            for (key, span) in term.targets {
                let Some((node, label)) = self.labels.get(key) else {
                    self.budget.error_position = Some(key.as_ptr() as usize);
                    return Err(format!("index target {key} must be defined before @index"));
                };
                refs.push((*node, key, label, span));
            }
            // Sort by document order, independently of declaration order.
            refs.sort_unstable_by_key(|(node, ..)| node.0);
            let mut b = Block {
                kind: "index-entry".into(),
                prefix: format!("{} ", term.display),
                id: format!("index-entry-{}", i + 1),
                node: NodeId(self.paper.blocks.len() + 1),
                span: offset..offset + "@index".len(),
                line: Some(line),
                ..Block::default()
            };
            b.text.push_str(&b.prefix);
            for (node, key, label, span) in refs {
                if !b.inlines.is_empty() {
                    b.text.push_str(", ");
                    b.inlines.push(Inline {
                        id: NodeId(0),
                        format: InlineFormat::default(),
                        span: span.start..span.start,
                        kind: InlineKind::Text(", ".into()),
                    });
                }
                b.text.push_str(label);
                b.inlines.push(Inline {
                    id: NodeId(0),
                    format: InlineFormat::default(),
                    span,
                    kind: InlineKind::Reference {
                        target: key.into(),
                        target_node: node,
                        custom: false,
                        label: label.clone(),
                    },
                });
            }
            self.paper.blocks.push(b);
            self.bodies.push("");
        }
        Ok(())
    }
}
