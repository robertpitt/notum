//! CommonMark input has its own grammar. Author text is never re-lexed as
//! Notum commands. Node positions always refer to the original UTF-8 file.
use super::*;
use markdown::{
    ParseOptions,
    mdast::{AlignKind, Node},
};

/// Parse a complete Markdown manuscript, including GFM tables and dollar math.
/// Standalone images are local asset requests, resolved by the project loader.
pub fn parse_markdown(source: &str) -> Result<ParsedPaper, ParseError> {
    validate_source(source)?;
    let mut options = ParseOptions::gfm();
    options.constructs.math_flow = true;
    options.constructs.math_text = true;
    let root = markdown::to_mdast(source, &options)
        .map_err(|e| ParseError::at(source, 0..0, e.to_string()))?;
    // GitHub accepts these aliases for comparison operators inside math.
    let mut defs = notum_math_expand::Definitions::default();
    for (name, value) in [("lt", "<"), ("gt", ">")] {
        defs.define(name, 0, value)
            .map_err(|e| ParseError::at(source, 0..0, e.message))?;
    }
    let mut doc = Reader {
        source,
        paper: default_paper(),
        serial: 0,
        groups: 0,
        destination_bytes: 0,
        cells: 0,
        budget: Budget {
            work_remaining: MAX_SOURCE,
            defs,
            ..Default::default()
        },
        definitions: HashMap::new(),
        targets: HashMap::new(),
        duplicates: HashMap::new(),
    };
    doc.index(&root, 0)?;
    doc.flow(&root, 0)?;
    for block in &mut doc.paper.blocks {
        for run in &mut block.inlines {
            if let InlineKind::Reference {
                target,
                label,
                target_node,
            } = &mut run.kind
            {
                if let Some((node, id)) = doc.targets.get(target) {
                    *target_node = *node;
                    target.clone_from(id);
                } else {
                    run.kind = InlineKind::Text(std::mem::take(label));
                }
            }
        }
    }
    let spans = doc.paper.blocks.iter().map(|b| b.span.clone()).collect();
    Ok(ParsedPaper {
        paper: doc.paper,
        spans,
    })
}

struct Reader<'a> {
    source: &'a str,
    paper: Paper,
    serial: usize,
    groups: usize,
    destination_bytes: usize,
    cells: usize,
    budget: Budget,
    definitions: HashMap<&'a str, &'a str>,
    targets: HashMap<String, (NodeId, String)>,
    duplicates: HashMap<String, usize>,
}
type Read<T> = Result<T, ParseError>;

fn span(node: &Node) -> Range<usize> {
    node.position()
        .map_or(0..0, |p| p.start.offset..p.end.offset)
}

fn children(node: &Node) -> &[Node] {
    node.children().map_or(&[], Vec::as_slice)
}

fn needs_separator(runs: &[Inline], next: &InlineKind) -> bool {
    use InlineKind::{External, Literal, Math, Reference, Text};
    if !matches!(next, External { .. } | Reference { .. } | Math(_)) {
        return false;
    }
    for previous in runs.iter().rev() {
        match &previous.kind {
            Text(s) | Literal(s) if !s.contains(char::is_whitespace) => continue,
            External { .. } | Reference { .. } => return true,
            Math(_) => return !matches!(next, Math(_)),
            _ => return false,
        }
    }
    false
}

fn slug(title: &str) -> String {
    title
        .trim()
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' | '\n' | '\t' => Some('-'),
            '-' | '_' => Some(c),
            _ if c.is_alphanumeric() => Some(c),
            _ => None,
        })
        .collect()
}

impl<'a> Reader<'a> {
    fn err(&self, node: &Node, message: &str) -> ParseError {
        ParseError::at(self.source, span(node), message)
    }

    fn index(&mut self, node: &'a Node, depth: usize) -> Read<()> {
        if depth > 128 {
            return Err(self.err(node, "Markdown nesting exceeds 128 levels"));
        }
        if let Node::Definition(d) = node {
            self.definitions.entry(&d.identifier).or_insert(&d.url);
        }
        for child in children(node) {
            self.index(child, depth + 1)?;
        }
        Ok(())
    }

    fn id(&mut self, node: &Node) -> Read<NodeId> {
        self.serial += 1;
        if self.serial > MAX_NODES {
            return Err(self.err(node, "too many Markdown nodes"));
        }
        Ok(NodeId(self.serial))
    }

    fn block(&mut self, node: &Node, kind: &str) -> Read<Block> {
        let id = self.id(node)?;
        Ok(Block {
            kind: kind.to_owned(),
            node: id,
            span: span(node),
            line: node.position().map(|p| p.start.line),
            id: format!("md:{}", id.0),
            ..Block::default()
        })
    }

    fn push(&mut self, node: &Node, b: Block) -> Read<()> {
        if self.paper.blocks.len() >= MAX_BLOCKS {
            return Err(self.err(node, "too many Markdown blocks"));
        }
        self.paper.blocks.push(b);
        Ok(())
    }

    fn flow(&mut self, parent: &Node, quote: usize) -> Read<()> {
        for node in children(parent) {
            let mut b = match node {
                Node::Definition(_) => continue,
                Node::Blockquote(_) => {
                    self.flow(node, quote + 1)?;
                    continue;
                }
                Node::List(_) => {
                    self.groups += 1;
                    self.list(node, 0)?;
                    continue;
                }
                Node::Heading(h) => {
                    let mut b = self.block(
                        node,
                        match h.depth {
                            1 => "title",
                            2 => "section",
                            3 => "subsection",
                            _ => "subsubsection",
                        },
                    )?;
                    self.prose(&mut b, node, InlineFormat::default())?;
                    let base = slug(&b.text);
                    if !base.is_empty() && base.len() <= 500 {
                        let mut key = base.clone();
                        let counter = self.duplicates.entry(base.clone()).or_default();
                        while self.targets.contains_key(&key) {
                            *counter += 1;
                            key = format!("{base}-{counter}");
                        }
                        // Fixed-page destinations accept ASCII keys. Preserve the
                        // original Unicode slug for matching the authored fragment.
                        b.id = if key.is_ascii() {
                            key.clone()
                        } else {
                            let mut id = String::from("md:u");
                            for c in key.chars() {
                                use std::fmt::Write;
                                write!(id, ":{:x}", c as u32).unwrap();
                            }
                            id
                        };
                        self.targets.insert(key.clone(), (b.node, b.id.clone()));
                        b.authored_label = Some(key);
                    }
                    b.keep_next = true;
                    b
                }
                Node::Code(c) if c.lang.as_deref() == Some("math") => {
                    self.display(node, &c.value)?
                }
                Node::Math(m) => self.display(node, &m.value)?,
                Node::Code(c) => {
                    let mut b = self.block(node, "code")?;
                    b.text = c.value.clone();
                    b
                }
                Node::Table(t) => self.table(node, &t.align)?,
                Node::ThematicBreak(_) => {
                    let mut b = self.block(node, "p")?;
                    b.text = "—  —  —".to_owned();
                    b.text_align = Some(TextAlign::Center);
                    b.inlines.push(Inline {
                        id: self.id(node)?,
                        span: span(node),
                        format: InlineFormat::default(),
                        kind: InlineKind::Text(b.text.clone()),
                    });
                    b
                }
                Node::FootnoteDefinition(def) => {
                    let mut b = self.block(node, "p")?;
                    b.prefix = format!("[{}] ", def.identifier);
                    b.text = b.prefix.clone();
                    self.prose(&mut b, node, InlineFormat::default())?;
                    b
                }
                _ => {
                    let mut b = self.block(node, "p")?;
                    if let [image] = children(node)
                        && let Some((alt, url)) = self.image(image)
                        && let Some(path) = notum_syntax::shortcuts::image_path(url)
                    {
                        self.charge_destination(node, path)?;
                        b.kind = "figure".into();
                        b.alt = Some(alt.to_owned());
                        b.image = Some((path.to_owned(), 1.));
                    }
                    self.prose(&mut b, node, InlineFormat::default())?;
                    b
                }
            };
            if quote != 0 && b.kind == "p" {
                b.inset_pt = Some(quote.min(4) as f64 * 12.);
                b.prefix.insert_str(0, "│ ");
                b.text.insert_str(0, "│ ");
            }
            self.push(node, b)?;
        }
        Ok(())
    }

    fn list(&mut self, node: &Node, depth: u8) -> Read<()> {
        let Node::List(list) = node else {
            unreachable!()
        };
        if depth >= 8 {
            return Err(self.err(node, "maximum eight list levels"));
        }
        let start = list.start.unwrap_or(1) as usize;
        for (i, item) in list.children.iter().enumerate() {
            let mut b = self.block(
                item,
                if list.ordered {
                    "ordered-item"
                } else {
                    "unordered-item"
                },
            )?;
            b.id = format!("md:list:{}-item-{}", self.groups, b.node.0);
            b.item = Some(ListItem {
                group: self.groups,
                index: i + 1,
                start,
                depth,
                ordered: list.ordered,
            });
            b.prefix = if list.ordered {
                format!("{}. ", start + i)
            } else {
                "• ".to_owned()
            };
            b.text = b.prefix.clone();
            if let Node::ListItem(it) = item
                && let Some(checked) = it.checked
            {
                let text = if checked { "[x] " } else { "[ ] " };
                b.text.push_str(text);
                b.inlines.push(Inline {
                    id: self.id(item)?,
                    span: span(item),
                    format: InlineFormat::default(),
                    kind: InlineKind::Text(text.into()),
                });
            }
            for child in children(item)
                .iter()
                .filter(|n| !matches!(n, Node::List(_)))
            {
                if b.text.len() > b.prefix.len() && !b.text.ends_with(' ') {
                    b.text.push(' ');
                    b.inlines.push(Inline {
                        id: self.id(child)?,
                        span: span(child),
                        format: InlineFormat::default(),
                        kind: InlineKind::Text(" ".into()),
                    });
                }
                self.prose(&mut b, child, InlineFormat::default())?;
            }
            self.push(item, b)?;
            for child in children(item).iter().filter(|n| matches!(n, Node::List(_))) {
                self.list(child, depth + 1)?;
            }
        }
        Ok(())
    }

    fn image<'n>(&self, node: &'n Node) -> Option<(&'n str, &'n str)>
    where
        'a: 'n,
    {
        match node {
            Node::Image(i) => Some((&i.alt, &i.url)),
            Node::ImageReference(i) => Some((&i.alt, self.definitions.get(i.identifier.as_str())?)),
            _ => None,
        }
    }

    // A short reference can repeat a long definition many times.
    fn charge_destination(&mut self, node: &Node, url: &str) -> Read<()> {
        self.destination_bytes += url.len();
        if self.destination_bytes > MAX_SOURCE {
            return Err(self.err(node, "expanded Markdown destinations exceed 16 MiB"));
        }
        Ok(())
    }

    fn display(&mut self, node: &Node, text: &str) -> Read<Block> {
        let mut b = self.block(node, "equation")?;
        let expr = self.budget.equation(text).map_err(|e| self.err(node, &e))?;
        if let Ok(tree) = notum_math_syntax::display_tree(&expr, b.node.0) {
            b.text = tree.mathml().to_owned();
            b.display_tree = Some(tree);
        } else {
            b.kind = "code".into();
            b.text = text.to_owned();
        }
        Ok(b)
    }

    fn prose(&mut self, b: &mut Block, node: &Node, mut format: InlineFormat) -> Read<()> {
        match node {
            Node::Strong(_) => format.bold = true,
            Node::Emphasis(_) => format.italic = true,
            _ => {}
        }
        let link = match node {
            Node::Link(v) => Some(v.url.as_str()),
            Node::LinkReference(v) => self.definitions.get(v.identifier.as_str()).copied(),
            _ => None,
        };
        if link.is_none() && node.children().is_some() {
            for child in children(node) {
                self.prose(b, child, format)?;
            }
            return Ok(());
        }
        let id = self.id(node)?;
        let mut label = match node {
            Node::Break(_) => "\n".into(),
            Node::FootnoteReference(r) => format!("[{}]", r.identifier),
            _ => node.to_string().replace(['\r', '\n'], " "),
        };
        if let Some((alt, _)) = self.image(node) {
            label = alt.to_owned();
        }
        // Block math can also occur inside a list item or a footnote.
        let math = match node {
            Node::InlineMath(m) => Some(&m.value),
            Node::Math(m) => Some(&m.value),
            Node::Code(c) if c.lang.as_deref() == Some("math") => Some(&c.value),
            _ => None,
        };
        let kind = if let Some(url) = link {
            self.charge_destination(node, url)?;
            if valid_https(url) {
                InlineKind::External {
                    url: url.to_owned(),
                    label: label.clone(),
                }
            } else if let Some(key) = url.strip_prefix('#').filter(|key| key.len() <= 512) {
                InlineKind::Reference {
                    target: key.into(),
                    label: label.clone(),
                    target_node: NodeId::default(),
                }
            } else {
                InlineKind::Text(label.clone())
            }
        } else if let Some(value) = math {
            let expr = self
                .budget
                .equation(value)
                .map_err(|e| self.err(node, &e))?;
            label = format!("${value}$");
            if let Ok(tree) = notum_math_syntax::inline_tree(&expr, &id.0.to_string(), false) {
                b.math.push(tree);
                InlineKind::Math(b.math.len() - 1)
            } else {
                InlineKind::Literal(label.clone())
            }
        } else if matches!(node, Node::InlineCode(_) | Node::Html(_) | Node::Code(_)) {
            InlineKind::Literal(label.clone())
        } else {
            InlineKind::Text(label.clone())
        };
        // A fixed-page word has a single link destination. Separate
        // adjacent linked runs and formulas only when they would collide.
        if needs_separator(&b.inlines, &kind) {
            let at = span(node).start;
            b.inlines.push(Inline {
                id: self.id(node)?,
                span: at..at,
                format: InlineFormat::default(),
                kind: InlineKind::Text(" ".into()),
            });
            b.text.push(' ');
        }
        b.text.push_str(&label);
        b.inlines.push(Inline {
            id,
            span: span(node),
            format,
            kind,
        });
        Ok(())
    }

    fn table(&mut self, node: &Node, alignment: &[AlignKind]) -> Read<Block> {
        let n = alignment.len();
        self.cells += n * children(node).len();
        if n == 0 || n > MAX_COLUMNS || self.cells > 65_536 {
            return Err(self.err(node, "table exceeds column or cell limit"));
        }
        let mut b = self.block(node, "table")?;
        let mut rows = vec![];
        let mut cells = vec![];
        for row in children(node) {
            let mut values = vec![];
            let mut grid = vec![];
            for column in 0..n {
                let mut cell = Block::default();
                if let Some(content) = children(row).get(column) {
                    self.prose(&mut cell, content, InlineFormat::default())?;
                }
                let mut math = cell.math.into_iter();
                let runs = cell
                    .inlines
                    .into_iter()
                    .map(|run| match run.kind {
                        InlineKind::Math(_) => CellRun::Math(math.next().unwrap()),
                        InlineKind::Text(t) if run.format.bold => CellRun::Strong(t),
                        InlineKind::Text(t) if run.format.italic => CellRun::Emphasis(t),
                        InlineKind::Text(t)
                        | InlineKind::Literal(t)
                        | InlineKind::External { label: t, .. }
                        | InlineKind::Reference { label: t, .. } => CellRun::Text(t),
                        _ => unreachable!(),
                    })
                    .collect();
                grid.push(TableCell {
                    column,
                    rows: 1,
                    columns: 1,
                    runs,
                });
                values.push(cell.text);
            }
            cells.push(grid);
            rows.push(values);
        }
        b.table = Some(Table {
            rows,
            cells,
            caption: String::new(),
            align: alignment
                .iter()
                .map(|a| {
                    match a {
                        AlignKind::Center => "center",
                        AlignKind::Right => "right",
                        _ => "left",
                    }
                    .to_owned()
                })
                .collect(),
            widths: vec![ColumnWidth::Auto; n],
            padding_pt: None,
            rules: TableRules::Rows,
            stripe: false,
            shaded_header: true,
            header_fill: None,
            header_color: None,
            header_face: None,
            cell_face: None,
            cell_color: None,
        });
        Ok(b)
    }
}
