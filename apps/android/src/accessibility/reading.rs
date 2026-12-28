//! Android speaks one virtual text view for the current fixed page. Only the
//! compiler's top-level fragments select content. In particular, an imported
//! image cannot insert text, markup or extra controls into the reading order.
use crate::document::Document;
use notum_document::language::{Block, CellRun, InlineKind};
use resvg::usvg::roxmltree::{self, Node};
use std::collections::HashMap;

const LIMIT: usize = 8192;
const MORE: &str = " Page text truncated.";

pub(super) fn page(doc: &Document, index: usize) -> String {
    let mut speech = Speech(format!("Page {} of {}.", index + 1, doc.pages.len()));
    let svg = &doc.pages[index].svg;
    if speech.read(svg, doc.blocks()).is_none() {
        speech.add("Page description unavailable.");
    }
    speech.0
}

struct Speech(String);

#[derive(serde::Deserialize)]
struct Order {
    order: Vec<String>,
}

impl Speech {
    fn add(&mut self, part: &str) {
        let part = part.trim();
        if part.is_empty() || self.0.len() + MORE.len() > LIMIT {
            return;
        }
        let space = LIMIT - self.0.len();
        if part.len() + 1 > space - MORE.len() {
            let end = part.floor_char_boundary(space.saturating_sub(MORE.len() + 1));
            if end > 0 {
                self.0.push(' ');
                self.0.push_str(&part[..end]);
            }
            self.0.push_str(MORE);
        } else {
            self.0.push(' ');
            self.0.push_str(part);
        }
    }

    fn read(&mut self, svg: &str, blocks: &[Block]) -> Option<()> {
        let xml = roxmltree::Document::parse_with_options(
            svg,
            roxmltree::ParsingOptions {
                nodes_limit: 200_000,
                ..Default::default()
            },
        )
        .ok()?;
        let root = xml.root_element();
        let metadata = root.children().find(|n| n.has_tag_name("metadata"))?;
        let order: Order = serde_json::from_str(metadata.text()?).ok()?;
        let mut rows = HashMap::<_, Vec<_>>::new();
        for row in root.children() {
            if let Some(id) = row.attribute("data-block") {
                rows.entry(id).or_default().push(row);
            }
        }
        let blocks: HashMap<_, _> = blocks
            .iter()
            .filter(|b| rows.contains_key(b.id.as_str()))
            .map(|b| (b.id.as_str(), b))
            .collect();
        // Deferred floats may paint before their introduction. Line labels
        // within a block already preserve logical order across bidi runs.
        for id in order.order {
            let block = blocks.get(id.as_str()).copied();
            let fragments = rows.remove(id.as_str()).unwrap_or_default();
            if let Some(block) = block
                && !block.math.is_empty()
                && block.kind != "figure"
                && self.inline_block(block, &fragments).is_some()
            {
                continue;
            }
            for row in fragments {
                if self.0.len() + MORE.len() > LIMIT {
                    return Some(());
                }
                self.fragment(row, block);
            }
        }
        Some(())
    }

    // Match the *whole* block against its rendered lines before substituting
    // semantic runs. A literal "x2", x subscript 2 and x squared can all
    // share a printed line label. Their math IDs remain distinct, even in RTL.
    fn inline_block(&mut self, block: &Block, rows: &[Node<'_, '_>]) -> Option<()> {
        if block.text.len() > LIMIT {
            return None;
        }
        let mut plain = block.prefix.clone();
        let mut replacements = vec![];
        let formulas: HashMap<_, _> = rows
            .iter()
            .flat_map(Node::descendants)
            .filter(is_math)
            .filter_map(|node| Some((node.attribute("id")?, node)))
            .collect();
        for run in &block.inlines {
            match &run.kind {
                InlineKind::Math(i) => {
                    let id = &block.math.get(*i)?.root().id;
                    let math = *formulas.get(id.as_str())?;
                    let start = plain.len();
                    plain.extend(tokens(math));
                    replacements.push((start..plain.len(), math));
                }
                InlineKind::Text(s)
                | InlineKind::Strong(s)
                | InlineKind::Emphasis(s)
                | InlineKind::Literal(s)
                | InlineKind::Reference { label: s, .. }
                | InlineKind::External { label: s, .. } => plain.push_str(s),
                InlineKind::Footnote(_) => {}
                InlineKind::Citation(_) => return None,
            }
        }
        let rendered = rows
            .iter()
            .filter_map(|row| row.attribute("aria-label"))
            .flat_map(str::split_whitespace);
        if !plain.split_whitespace().eq(rendered) {
            return None;
        }
        let mut at = 0;
        for (range, math) in replacements {
            self.add(&plain[at..range.start]);
            self.math(math, 0);
            at = range.end;
        }
        self.add(&plain[at..]);
        Some(())
    }

    fn fragment(&mut self, row: Node<'_, '_>, block: Option<&Block>) {
        let label = row.attribute("aria-label").unwrap_or_default();
        match row.attribute("data-kind") {
            Some("figure") => {
                let description = block.and_then(|b| b.alt.as_deref()).unwrap_or_default();
                self.add("Figure.");
                self.add(description);
                if !label.is_empty() && label != description {
                    self.add(label);
                } else if description.is_empty() {
                    self.add("Description unavailable.");
                }
            }
            Some("equation") => {
                self.add("Equation");
                self.add(label);
                if let Some(math) = row.descendants().find(is_math) {
                    self.math(math, 0);
                }
                self.add("End equation.");
            }
            Some("table") => {
                if self.table_row(row, block).is_none() {
                    self.add(label);
                }
            }
            _ => self.prose(row, label),
        }
    }

    // A table label contains the authored equation spelling. Select the
    // actual row, including a repeated header, and use its resolved runs.
    fn table_row(&mut self, row: Node<'_, '_>, block: Option<&Block>) -> Option<()> {
        let table = block?.table.as_ref()?;
        let index = row
            .first_element_child()?
            .attribute("aria-rowindex")?
            .parse::<usize>()
            .ok()?
            .checked_sub(1)?;
        for (cell, text) in table.cells.get(index)?.iter().zip(table.rows.get(index)?) {
            if cell.runs.is_empty() {
                self.add(text);
            }
            for run in &cell.runs {
                match run {
                    CellRun::Math(tree) => {
                        if let Ok(doc) = roxmltree::Document::parse(tree.mathml()) {
                            self.math(doc.root_element(), 0);
                        }
                    }
                    CellRun::Text(s) | CellRun::Strong(s) | CellRun::Emphasis(s) => self.add(s),
                }
            }
        }
        Some(())
    }

    fn prose(&mut self, row: Node<'_, '_>, mut label: &str) {
        // A block may cross a page boundary or include generated citations.
        // Keep the current fragment and replace only unambiguous runs.
        let mut extra = Vec::new();
        for math in row.descendants().filter(is_math) {
            let flat: String = tokens(math).collect();
            if !flat.is_empty()
                && let Some((before, after)) = label.split_once(&flat)
                && !after.contains(&flat)
            {
                self.add(before);
                self.math(math, 0);
                label = after;
            } else {
                extra.push(math);
            }
        }
        self.add(label);
        for math in extra {
            self.add("Inline math.");
            self.math(math, 0);
        }
    }

    // Spell out structural boundaries even when the reader ignores symbols.
    fn math(&mut self, node: Node<'_, '_>, depth: usize) {
        if depth > 256 || self.0.len() + MORE.len() > LIMIT {
            return;
        }
        let (start, second, third, end) = match node.tag_name().name() {
            "mfrac" if node.attribute("linethickness") == Some("0") => {
                ("stack", "above", "", "end stack")
            }
            "mfrac" => ("fraction numerator", "denominator", "", "end fraction"),
            "msqrt" => ("square root of", "", "", "end root"),
            "mroot" => ("root of", "index", "", "end root"),
            "msub" => ("", "subscript", "", "end subscript"),
            "msup" => ("", "superscript", "", "end superscript"),
            "msubsup" => ("", "subscript", "superscript", "end scripts"),
            "mmultiscripts" => ("", "", "left subscript", "end left scripts"),
            "menclose" => ("boxed", "", "", "end box"),
            "munder" => ("", "under", "", "end under"),
            "mover" => ("", "over", "", "end over"),
            "munderover" => ("", "under", "over", "end limits"),
            "mtable" => ("table", "", "", "end table"),
            "mtr" => ("row", "", "", "end row"),
            "mtd" => ("cell", "", "", ""),
            _ => ("", "", "", ""),
        };
        self.add(start);
        if let Some(text) = node.text() {
            self.add(match text {
                "=" => "equals",
                "+" => "plus",
                "−" | "-" => "minus",
                "×" => "times",
                "÷" => "divided by",
                "≤" => "less than or equal to",
                "≥" => "greater than or equal to",
                "<" => "less than",
                ">" => "greater than",
                "≠" => "not equal to",
                "∑" => "sum",
                "∫" => "integral",
                "∞" => "infinity",
                "(" => "open parenthesis",
                ")" => "close parenthesis",
                "[" => "open bracket",
                "]" => "close bracket",
                _ => text,
            });
        }
        for (i, child) in node.children().filter(Node::is_element).enumerate() {
            match i {
                1 => self.add(second),
                2 => self.add(third),
                3 if node.has_tag_name("mmultiscripts") => self.add("left superscript"),
                _ => {}
            }
            self.math(child, depth + 1);
        }
        self.add(end);
    }
}

fn tokens<'a>(node: Node<'a, '_>) -> impl Iterator<Item = &'a str> {
    node.descendants()
        .filter(Node::is_text)
        .filter_map(|n| n.text())
}

fn is_math(node: &Node<'_, '_>) -> bool {
    node.has_tag_name(("http://www.w3.org/1998/Math/MathML", "math"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Compiler;
    use notum_document::SourceKind;

    const SAMPLE: &str = r#"Intro $x_i$ here.
@draw(alt: "Red & green paths", caption: "Routes.") {
@canvas(width: 160, height: 100)
@path("M 10 10 Q 20 60 50 50")
@label((85,50), $z_i$, color: red)
}
@equation { x_i^2 = \frac{\sqrt{a}}{b+1} }
Done.
@pagebreak
Another page."#;

    fn read(compiler: &mut Compiler, source: &str, index: usize) -> String {
        let build = compiler.compile(source.into(), SourceKind::Notum);
        page(&build.result.unwrap(), index)
    }

    #[test]
    fn page_includes_description_caption_and_structured_math_once() {
        let mut compiler = Compiler::new();
        let spoken = read(&mut compiler, SAMPLE, 0);
        assert!(
            spoken.starts_with(
                "Page 1 of 2. Intro x subscript i end subscript here. Figure. Red & green paths"
            ),
            "{spoken}"
        );
        assert!(spoken.contains("Routes. Equation (1) x subscript i superscript 2 end scripts equals fraction numerator square root of a end root denominator b plus 1 end fraction End equation. Done."), "{spoken}");
        assert_eq!(spoken.matches("Red & green paths").count(), 1);
        assert!(!spoken.contains("z subscript") && !spoken.contains('@'));
        assert_eq!(read(&mut compiler, SAMPLE, 1), "Page 2 of 2. Another page.");
    }

    #[test]
    fn identical_flat_labels_keep_their_inline_roles() {
        let text = "Compare x2 with $x^2$ and $x_2$ here.";
        assert_eq!(
            read(&mut Compiler::new(), text, 0),
            "Page 1 of 1. Compare x2 with x superscript 2 end superscript and x subscript 2 end subscript here."
        );
    }

    #[test]
    fn narration_tracks_edits_and_undo_after_a_failed_revision() {
        let mut compiler = Compiler::new();
        let initial = read(&mut compiler, SAMPLE, 0);
        let bad = compiler.compile("@equation {".into(), SourceKind::Notum);
        assert!(bad.result.is_err());
        let edit = SAMPLE.replace("Red & green", "Blue").replace("b+1", "c-3");
        let next = read(&mut compiler, &edit, 0);
        assert!(
            next.contains("Blue paths") && next.contains("denominator c minus 3"),
            "{next}"
        );
        assert!(!next.contains("Red & green"));
        assert_eq!(next, read(&mut Compiler::new(), &edit, 0));
        assert_eq!(initial, read(&mut compiler, SAMPLE, 0));
    }

    #[test]
    fn logical_order_excludes_nested_artwork_and_other_metadata() {
        let mut speech = Speech("Page 1.".into());
        speech
            .read(
                r#"<svg><metadata>{"order":["intro","art","exit"]}</metadata>
<g data-block="art" data-kind="figure" aria-label="Caption.">
  <svg><g data-block="intro" aria-label="Untrusted."/><g role="img" aria-label="Fake."/></svg>
</g>
<g data-block="intro" aria-label="Start."/>
<g data-block="exit" aria-label="End."/>
</svg>"#,
                &[],
            )
            .unwrap();
        assert_eq!(speech.0, "Page 1. Start. Figure. Caption. End.");
    }

    #[test]
    fn table_cell_and_matrix_keep_their_structure() {
        let source = r#"@table(rich: true) {
Name | Value
Sum | $\frac{1}{2}$
}
@equation { \begin{matrix}a&b\\c&d\end{matrix} }"#;
        let spoken = read(&mut Compiler::new(), source, 0);
        assert!(
            spoken.contains("Sum fraction numerator 1 denominator 2 end fraction"),
            "{spoken}"
        );
        assert!(
            spoken.contains("table row cell a cell b end row row cell c cell d end row end table"),
            "{spoken}"
        );
    }

    #[test]
    fn long_paragraph_matches_only_the_fragments_on_each_page() {
        let source = format!("First $a^2$ {} last $b_3$ marker.", "word ".repeat(1600));
        let doc = Compiler::new()
            .compile(source, SourceKind::Notum)
            .result
            .unwrap();
        assert!(doc.pages.len() > 1);
        let first = page(&doc, 0);
        let last = page(&doc, doc.pages.len() - 1);
        assert!(first.contains("First a superscript 2") && !first.contains("marker."));
        assert!(last.contains("last b subscript 3") && !last.contains("First"));
    }

    #[test]
    fn gallery_pages_expose_readable_content_within_the_label_budget() {
        let source = notem_ui::TEMPLATES[notem_ui::KITCHEN_SYNC].source;
        let doc = Compiler::new()
            .compile(source.into(), SourceKind::Notum)
            .result
            .unwrap();
        for i in 0..doc.pages.len() {
            let text = page(&doc, i);
            assert!(
                !text.contains("Page description unavailable."),
                "page {}",
                i + 1
            );
            assert!(text.len() > 30 && text.len() <= LIMIT, "page {}", i + 1);
        }
    }

    #[test]
    fn label_budget_preserves_utf8_and_marks_truncation() {
        let mut speech = Speech("Page 1.".into());
        speech.add(&"🎼".repeat(5000));
        speech.add("More.");
        assert!(speech.0.ends_with(MORE));
        assert!(speech.0.len() <= LIMIT);
    }
}
