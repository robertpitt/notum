//! Lower semantic runs into unbreakable words. Whitespace in a resolved label
//! stays inside its link. Adjacent punctuation stays with its expression.
use super::{Block, Result};
use notum_citations::References;
use notum_parser::InlineKind;
use serde_json::Value;

pub(super) enum Insert<'a> {
    Formula(&'a notum_math_syntax::Tree),
    Footnote(usize),
}

#[derive(Default)]
pub(super) struct Word<'a> {
    pub text: String,
    pub face: Option<usize>,
    pub link: Option<String>,
    /// Multiple inserts may share a UTF-8 byte offset in the word.
    pub inserts: Vec<(usize, Insert<'a>)>,
}

/// Generated content and ordinary table cells are literal. They cannot create markup,
/// citation references or equation slots.
pub(super) fn plain(text: &str) -> Vec<Word<'_>> {
    text.split_ascii_whitespace()
        .map(|word| Word {
            text: word.replace('\u{a0}', " "),
            ..Word::default()
        })
        .collect()
}

#[derive(Default)]
struct Builder<'a> {
    words: Vec<Word<'a>>,
    current: Word<'a>,
}

impl Builder<'_> {
    fn space(&mut self) {
        if !self.current.text.is_empty() || !self.current.inserts.is_empty() {
            self.words.push(std::mem::take(&mut self.current));
        }
    }
    fn text(&mut self, text: &str, face: Option<usize>) {
        for part in text.split_inclusive(char::is_whitespace) {
            let word = part.trim_end();
            if !word.is_empty() {
                self.current.text.push_str(word);
                if face.is_some() {
                    self.current.face = face;
                }
            }
            if word.len() != part.len() {
                self.space();
            }
        }
    }
    fn link(&mut self, key: &str, label: &str, face: Option<usize>) -> Result<()> {
        if !notum_parser::valid_https(key)
            && (key.is_empty()
                || !key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-.:".contains(&b)))
        {
            return Err("invalid link target".into());
        }
        if self.current.link.is_some() || !self.current.inserts.is_empty() {
            return Err("separate adjacent links and formulas with spaces".into());
        }
        self.current.link = Some(key.into());
        self.current.face = face.or(self.current.face);
        self.current
            .text
            .push_str(&label.split_whitespace().collect::<Vec<_>>().join(" "));
        Ok(())
    }
}

pub(super) fn cell_words<'a>(label: &'a str, cell: &'a notum_parser::TableCell) -> Vec<Word<'a>> {
    use notum_parser::CellRun;
    if cell.runs.is_empty() {
        return plain(label);
    }
    let mut out = Builder::default();
    for run in &cell.runs {
        match run {
            CellRun::Text(s) => out.text(s, None),
            CellRun::Strong(s) => out.text(s, Some(1)),
            CellRun::Emphasis(s) => out.text(s, Some(2)),
            CellRun::Math(xml) => out
                .current
                .inserts
                .push((out.current.text.len(), Insert::Formula(xml))),
        }
    }
    out.space();
    out.words
}

/// CSL labels and linked pieces are ordered by occurrence, not by source key.
pub(super) struct Flow<'a> {
    pub refs: &'a References,
    pub occurrences: Vec<Value>,
    pub citation: usize,
    pub table: usize,
}

impl Flow<'_> {
    pub fn words<'a>(&mut self, block: &'a Block) -> Result<Vec<Word<'a>>> {
        let mut output = Builder::default();
        match block.kind.as_str() {
            "theorem" => output.text(&block.prefix, Some(1)),
            "proof" => output.text(&block.prefix, Some(2)),
            "footnote" => output.text(&format!("{}. ", block.note), None),
            "table" => {
                self.table += 1;
                let table = block.table.as_ref().ok_or("missing table data")?;
                output.text(&format!("Table {}. {}", self.table, table.caption), None);
            }
            _ => output.text(&block.prefix, None),
        }
        for run in &block.inlines {
            // Fixed text faces are regular, bold and italic. The innermost
            // simple run takes priority over its surrounding emphasis.
            let face = if run.format.italic {
                Some(2)
            } else if run.format.bold {
                Some(1)
            } else {
                None
            };
            match &run.kind {
                InlineKind::Text(text) | InlineKind::Literal(text) => output.text(text, face),
                InlineKind::Strong(text) => output.text(text, Some(1)),
                InlineKind::Emphasis(text) => output.text(text, Some(2)),
                InlineKind::Reference { target, label, .. } => output.link(target, label, face)?,
                InlineKind::External { url, label } => {
                    if !notum_parser::valid_https(url) {
                        return Err("invalid external link target".into());
                    }
                    for (i, word) in label.split_whitespace().enumerate() {
                        if i > 0 {
                            output.space();
                        }
                        output.link(url, word, face)?;
                    }
                }
                InlineKind::Footnote(n) => output
                    .current
                    .inserts
                    .push((output.current.text.len(), Insert::Footnote(*n))),
                InlineKind::Math(i) => {
                    if output.current.link.is_some() {
                        return Err("separate adjacent links and formulas with spaces".into());
                    }
                    let formula = block.math.get(*i).ok_or("missing inline equation")?;
                    output
                        .current
                        .inserts
                        .push((output.current.text.len(), Insert::Formula(formula)));
                }
                InlineKind::Citation(i) => {
                    let cite = block.cites.get(*i).ok_or("missing citation")?;
                    let n = self.citation;
                    let occurrence = self
                        .refs
                        .occurrences
                        .get(n)
                        .ok_or("missing citation occurrence")?;
                    if cite.occurrence != run.id || occurrence.id != run.id {
                        return Err("inconsistent citation order".into());
                    }
                    let label = self.refs.citations.get(n).ok_or("missing citation label")?;
                    let parts = self.refs.parts.get(n).ok_or("missing citation parts")?;
                    let mut keys = Vec::with_capacity(parts.len());
                    for (index, part) in parts {
                        if !keys.is_empty() {
                            output.space();
                        }
                        let key = cite.keys.get(*index).ok_or("invalid citation target")?;
                        output.link(&format!("bib-{key}"), part, face)?;
                        keys.push(key);
                    }
                    if keys.len() != cite.keys.len() {
                        return Err(format!("unsupported collapsed citation {label}").into());
                    }
                    self.occurrences.push(serde_json::json!({"id":block.id,"keys":keys,"label":label,"locator":cite.page}));
                    self.citation += 1;
                }
            }
        }
        output.space();
        // Printed contents use the number as a hanging marker. The logical
        // paragraph keeps its full reference label and separator for HTML.
        if block.outline_level.is_some_and(|level| level > 0)
            && let Some(marker) = output.words.first_mut()
            && let Some((_, number)) = marker.text.rsplit_once(' ')
        {
            marker.text = number.to_owned();
            if output.words.get(1).is_some_and(|word| word.text == "—") {
                output.words.remove(1);
            }
        }
        Ok(output.words)
    }
}
