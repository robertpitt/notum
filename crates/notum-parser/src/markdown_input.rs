//! CommonMark input has its own grammar. Author text is never re-lexed as
//! Notum commands. Node positions always refer to the original UTF-8 file.
use super::*;
use blocks::{Content, Form, Item, Node};
use std::collections::HashSet;

mod blocks;
mod entities;
mod inline;
mod markers;

#[derive(Default)]
struct References {
    links: HashMap<String, String>,
    notes: HashSet<String>,
}

#[derive(Debug)]
struct Run {
    span: Range<usize>,
    format: InlineFormat,
    text: String,
    kind: Kind,
}

#[derive(Debug)]
enum Kind {
    Text,
    Literal,
    Math,
    Break,
    Link(String),
    Image(String),
    LinkRef(String),
    ImageRef(String),
}

/// Parse a complete Markdown manuscript, including GFM tables and dollar math.
/// Standalone images are local asset requests, resolved by the project loader.
pub fn parse_markdown(source: &str) -> Result<ParsedPaper, ParseError> {
    validate_source(source)?;
    let (nodes, refs) = blocks::scan(source)?;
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
        refs: &refs,
        budget: Budget {
            work_remaining: MAX_SOURCE,
            defs,
            ..Default::default()
        },
        targets: HashMap::new(),
        duplicates: HashMap::new(),
    };
    doc.flow(&nodes, 0)?;
    for block in &mut doc.paper.blocks {
        for run in &mut block.inlines {
            if let InlineKind::Reference {
                target,
                label,
                target_node,
                ..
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
    refs: &'a References,
    budget: Budget,
    targets: HashMap<String, (NodeId, String)>,
    duplicates: HashMap<String, usize>,
}
type Read<T> = Result<T, ParseError>;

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
    fn id(&mut self, span: &Range<usize>) -> Read<NodeId> {
        self.serial += 1;
        if self.serial > MAX_NODES {
            return Err(ParseError::at(
                self.source,
                span.clone(),
                "too many Markdown nodes",
            ));
        }
        Ok(NodeId(self.serial))
    }

    fn block(&mut self, span: &Range<usize>, line: usize, kind: &str) -> Read<Block> {
        if self.paper.blocks.len() >= MAX_BLOCKS {
            return Err(ParseError::at(
                self.source,
                span.clone(),
                "too many Markdown blocks",
            ));
        }
        let id = self.id(span)?;
        Ok(Block {
            kind: kind.to_owned(),
            node: id,
            span: span.clone(),
            line: Some(line),
            id: format!("md:{}", id.0),
            ..Block::default()
        })
    }

    fn flow(&mut self, nodes: &[Node], quote: usize) -> Read<()> {
        for node in nodes {
            match &node.form {
                Form::Definition => continue,
                Form::Quote(children) => self.flow(children, quote + 1)?,
                Form::List(start, items) => {
                    self.groups += 1;
                    self.list(*start, items, 0, quote + 1)?;
                }
                _ => self.lower(node, quote)?,
            }
        }
        Ok(())
    }

    fn lower(&mut self, node: &Node, quote: usize) -> Read<()> {
        let kind = match node.form {
            Form::Heading(1, _) => "title",
            Form::Heading(2, _) => "section",
            Form::Heading(3, _) => "subsection",
            Form::Heading(..) => "subsubsection",
            Form::Code { math: true, .. } => "equation",
            Form::Code { .. } => "code",
            Form::Table(..) => "table",
            _ => "p",
        };
        let mut b = self.block(&node.span, node.line, kind)?;
        let depth = quote + 1;
        match &node.form {
            Form::Heading(_, body) => {
                self.inlines(&mut b, body, depth, false, false)?;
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
            }
            Form::Code { math: true, value } => {
                let expr = self
                    .budget
                    .equation(value)
                    .map_err(|e| ParseError::at(self.source, node.span.clone(), e))?;
                if let Ok(tree) = notum_math_syntax::display_tree(&expr, b.node.0) {
                    b.text = tree.mathml().to_owned();
                    b.display_tree = Some(tree);
                } else {
                    b.kind = "code".into();
                    b.text.clone_from(value);
                }
            }
            Form::Code { value, .. } => b.text.clone_from(value),
            Form::Table(align, rows) => b.table = Some(self.table(rows, align, depth)?),
            Form::Rule => {
                b.text = "—  —  —".to_owned();
                b.text_align = Some(TextAlign::Center);
                b.inlines.push(Inline {
                    id: self.id(&node.span)?,
                    span: node.span.clone(),
                    format: InlineFormat::default(),
                    kind: InlineKind::Text(b.text.clone()),
                });
            }
            Form::Note(id, _) => {
                b.prefix = format!("[{id}] ");
                b.text.clone_from(&b.prefix);
                self.prose(&mut b, node, depth)?;
            }
            Form::Prose(body) => self.inlines(&mut b, body, depth, false, true)?,
            Form::Html(_) => self.prose(&mut b, node, depth)?,
            _ => unreachable!(),
        }
        if quote != 0 && b.kind == "p" {
            b.inset_pt = Some(quote.min(4) as f64 * 12.);
            b.prefix.insert_str(0, "│ ");
            b.text.insert_str(0, "│ ");
        }
        self.paper.blocks.push(b);
        Ok(())
    }

    fn list(
        &mut self,
        number: Option<usize>,
        items: &[Item],
        depth: u8,
        nesting: usize,
    ) -> Read<()> {
        let ordered = number.is_some();
        let start = number.unwrap_or(1);
        for (i, item) in items.iter().enumerate() {
            let kind = if ordered {
                "ordered-item"
            } else {
                "unordered-item"
            };
            let mut b = self.block(&item.span, item.line, kind)?;
            b.id = format!("md:list:{}-item-{}", self.groups, b.node.0);
            b.item = Some(ListItem {
                group: self.groups,
                index: i + 1,
                start,
                depth,
                ordered,
            });
            b.prefix = if ordered {
                format!("{}. ", start + i)
            } else {
                "• ".to_owned()
            };
            b.text = b.prefix.clone();
            if let Some(checked) = item.checked {
                let text = if checked { "[x] " } else { "[ ] " };
                b.text.push_str(text);
                b.inlines.push(Inline {
                    id: self.id(&item.span)?,
                    span: item.span.clone(),
                    format: InlineFormat::default(),
                    kind: InlineKind::Text(text.into()),
                });
            }
            for child in item
                .children
                .iter()
                .filter(|n| !matches!(n.form, Form::List(..)))
            {
                if b.text.len() > b.prefix.len() && !b.text.ends_with(' ') {
                    b.text.push(' ');
                    b.inlines.push(Inline {
                        id: self.id(&child.span)?,
                        span: child.span.clone(),
                        format: InlineFormat::default(),
                        kind: InlineKind::Text(" ".into()),
                    });
                }
                self.prose(&mut b, child, nesting + 2)?;
            }
            self.paper.blocks.push(b);
            for child in &item.children {
                if let Form::List(start, items) = &child.form {
                    self.list(*start, items, depth + 1, nesting + 2)?;
                }
            }
        }
        Ok(())
    }

    // In a list item or a footnote the surrounding block owns the inline
    // output, including math that would otherwise be a display equation.
    fn prose(&mut self, b: &mut Block, node: &Node, depth: usize) -> Read<()> {
        match &node.form {
            Form::Prose(body) | Form::Heading(_, body) => {
                self.inlines(b, body, depth, false, false)?
            }
            Form::Quote(nodes) | Form::Note(_, nodes) => {
                for child in nodes {
                    self.prose(b, child, depth + 1)?;
                }
            }
            Form::List(_, items) => {
                for item in items {
                    for child in &item.children {
                        self.prose(b, child, depth + 2)?;
                    }
                }
            }
            Form::Table(_, rows) => {
                for row in rows {
                    for cell in markers::cells(row) {
                        self.inlines(b, &Content::new(self.source, cell), depth + 2, true, false)?;
                    }
                }
            }
            Form::Html(value) | Form::Code { value, .. } => {
                let math = matches!(node.form, Form::Code { math: true, .. });
                self.run(
                    b,
                    Run {
                        span: node.span.clone(),
                        format: InlineFormat::default(),
                        text: value.clone(),
                        kind: if math { Kind::Math } else { Kind::Literal },
                    },
                )?;
            }
            Form::Rule | Form::Definition => {
                self.run(
                    b,
                    Run {
                        span: node.span.clone(),
                        format: InlineFormat::default(),
                        text: String::new(),
                        kind: Kind::Text,
                    },
                )?;
            }
        }
        Ok(())
    }

    fn inlines(
        &mut self,
        b: &mut Block,
        body: &Content,
        depth: usize,
        cell: bool,
        figure: bool,
    ) -> Read<()> {
        let runs = inline::parse(&body.text, self.refs, cell, depth)
            .map_err(|(range, message)| ParseError::at(self.source, body.span(range), message))?;
        if figure
            && let [image] = runs.as_slice()
            && image.span == (0..body.text.len())
        {
            let url = match &image.kind {
                Kind::Image(url) => Some(url.as_str()),
                Kind::ImageRef(id) => self.refs.links.get(id).map(String::as_str),
                _ => None,
            };
            if let Some(path) = url.and_then(notum_syntax::shortcuts::image_path) {
                self.charge_destination(&b.span, path)?;
                b.kind = "figure".into();
                b.alt = Some(image.text.clone());
                b.image = Some((path.to_owned(), 1.));
            }
        }
        for mut run in runs {
            body.locate(&mut run);
            self.run(b, run)?;
        }
        Ok(())
    }

    // A short reference can repeat a long definition many times.
    fn charge_destination(&mut self, span: &Range<usize>, url: &str) -> Read<()> {
        self.destination_bytes += url.len();
        if self.destination_bytes > MAX_SOURCE {
            return Err(ParseError::at(
                self.source,
                span.clone(),
                "expanded Markdown destinations exceed 16 MiB",
            ));
        }
        Ok(())
    }

    fn run(&mut self, b: &mut Block, run: Run) -> Read<()> {
        let Run {
            span,
            format,
            mut text,
            kind,
        } = run;
        let id = self.id(&span)?;
        if !matches!(
            kind,
            Kind::Math | Kind::Break | Kind::Image(_) | Kind::ImageRef(_)
        ) && text.contains(['\r', '\n'])
        {
            text = text.replace(['\r', '\n'], " ");
        }
        let mut math_label = None;
        let kind = match kind {
            Kind::Link(_) | Kind::LinkRef(_) => {
                let url = match &kind {
                    Kind::Link(url) => url,
                    Kind::LinkRef(name) => &self.refs.links[name],
                    _ => unreachable!(),
                };
                self.charge_destination(&span, url)?;
                if valid_https(url) {
                    InlineKind::External {
                        url: url.clone(),
                        label: text,
                    }
                } else if let Some(key) = url.strip_prefix('#').filter(|key| key.len() <= 512) {
                    InlineKind::Reference {
                        target: key.into(),
                        label: text,
                        target_node: NodeId::default(),
                        custom: true,
                    }
                } else {
                    InlineKind::Text(text)
                }
            }
            Kind::Math => {
                let expr = self
                    .budget
                    .equation(&text)
                    .map_err(|e| ParseError::at(self.source, span.clone(), e))?;
                if let Ok(tree) = notum_math_syntax::inline_tree(&expr, &id.0.to_string(), false) {
                    math_label = Some(text);
                    b.math.push(tree);
                    InlineKind::Math(b.math.len() - 1)
                } else {
                    InlineKind::Literal(format!("${text}$"))
                }
            }
            Kind::Literal => InlineKind::Literal(text),
            _ => InlineKind::Text(text),
        };
        // A fixed-page word has a single link destination. Separate
        // adjacent linked runs and formulas only when they would collide.
        if needs_separator(&b.inlines, &kind) {
            let at = span.start;
            b.inlines.push(Inline {
                id: self.id(&span)?,
                span: at..at,
                format: InlineFormat::default(),
                kind: InlineKind::Text(" ".into()),
            });
            b.text.push(' ');
        }
        match &kind {
            InlineKind::Text(label)
            | InlineKind::Literal(label)
            | InlineKind::External { label, .. }
            | InlineKind::Reference { label, .. } => b.text.push_str(label),
            InlineKind::Math(_) => {
                b.text.push('$');
                b.text.push_str(&math_label.unwrap());
                b.text.push('$');
            }
            _ => unreachable!(),
        }
        b.inlines.push(Inline {
            id,
            span,
            format,
            kind,
        });
        Ok(())
    }

    fn table(&mut self, source_rows: &[&str], alignment: &[&str], depth: usize) -> Read<Table> {
        let n = alignment.len();
        let mut rows = Vec::with_capacity(source_rows.len());
        let mut cells = Vec::with_capacity(source_rows.len());
        for row in source_rows {
            let mut values = Vec::with_capacity(n);
            let mut grid = Vec::with_capacity(n);
            let mut content = markers::cells(row);
            for column in 0..n {
                let mut cell = Block::default();
                if let Some(text) = content.next() {
                    self.inlines(
                        &mut cell,
                        &Content::new(self.source, text),
                        depth + 2,
                        true,
                        false,
                    )?;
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
        Ok(Table {
            rows,
            cells,
            caption: String::new(),
            align: alignment.iter().map(|s| (*s).to_owned()).collect(),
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
        })
    }
}
