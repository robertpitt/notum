//! Expand the numbered placeholders emitted by Notum's completion catalog.
use super::Completion;
use std::ops::Range;

/// Ready-to-insert text and tab-order selections in UTF-8 bytes relative to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expansion {
    pub text: String,
    pub stops: Vec<Range<usize>>,
}

impl Completion {
    /// Indent continuation lines using the leading whitespace at the insertion.
    /// The last stop is the final caret, even for plain completions.
    pub fn expand(&self, indent: &str) -> Expansion {
        let Some(template) = &self.snippet else {
            let end = self.insert_text.len();
            return Expansion {
                text: self.insert_text.clone(),
                stops: Vec::from_iter(std::iter::once(end..end)),
            };
        };
        let mut text = String::with_capacity(template.len());
        let mut fields = Vec::new();
        let mut cursor = None;
        for (line_no, line) in template.split('\n').enumerate() {
            if line_no > 0 {
                text.push('\n');
                text.push_str(indent);
            }
            let mut rest = line;
            while let Some((plain, tail)) = rest.split_once("${") {
                text.push_str(plain);
                let Some((placeholder, after)) = tail.split_once('}') else {
                    text.push_str("${");
                    rest = tail;
                    break;
                };
                let (number, default) = placeholder.split_once(':').unwrap_or((placeholder, ""));
                match number.parse::<usize>() {
                    Ok(0) => cursor = Some(text.len()),
                    Ok(n) => {
                        let start = text.len();
                        text.push_str(default);
                        fields.push((n, start..text.len()));
                    }
                    Err(_) => text.push_str(&rest[plain.len()..rest.len() - after.len()]),
                }
                rest = after;
            }
            text.push_str(rest);
        }
        fields.sort_by_key(|(number, _)| *number);
        let end = cursor.unwrap_or(text.len());
        let stops = fields
            .into_iter()
            .map(|(_, range)| range)
            .chain(std::iter::once(end..end))
            .collect();
        Expansion { text, stops }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CompletionKind;
    #[test]
    fn defaults_preserve_unicode_and_tab_order() {
        let mut item = Completion::new(CompletionKind::Command, "@item", "test", 0..0);
        let plain = item.expand("");
        assert_eq!(plain.stops.len(), 1);
        assert_eq!(plain.stops[0], 5..5);
        item.snippet = Some("@item(${2:🌊}) {\n    ${1:Å}\n${0}}".into());
        let result = item.expand("  ");
        assert_eq!(result.text, "@item(🌊) {\n      Å\n  }");
        assert_eq!(&result.text[result.stops[0].clone()], "Å");
        assert_eq!(&result.text[result.stops[1].clone()], "🌊");
        assert_eq!(result.stops[2].start, result.text.len() - 1);
    }
    #[test]
    fn every_catalog_snippet_has_valid_selection_ranges() {
        use notum_schema::Context::*;
        for context in [
            Document, Body, Inline, Row, Panel, Box, Chart, Graph, Group, Draw, Plot, Math, Table,
        ] {
            for spec in notum_schema::commands(context) {
                let mut item = Completion::new(CompletionKind::Command, spec.name, "", 0..0);
                item.snippet = Some(spec.snippet.into());
                let e = item.expand("  ");
                assert!(!e.text.contains("${"), "{e:?}");
                assert!(e.stops.last().unwrap().is_empty());
                for r in e.stops {
                    assert!(e.text.get(r).is_some());
                }
            }
        }
    }
}
