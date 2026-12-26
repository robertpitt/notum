//! Optional advice on an already analysed revision. No I/O or layout.
use crate::{Analysis, SymbolKind, symbols};
use notum_diagnostics::{Diagnostic, Severity};
use notum_syntax::{Mode, TokenKind};
use std::collections::HashSet;

impl Analysis {
    /// Additional warnings in source order. These never change build validity.
    pub fn lint(&self) -> Vec<Diagnostic> {
        let mut warnings = Vec::new();
        let used: HashSet<_> = self
            .references
            .iter()
            .filter(|r| r.kind == SymbolKind::Dataset)
            .map(|r| r.name.as_str())
            .collect();
        for file in self.files.ids() {
            let tree = &self.trees[file.0];
            let source = self.files.source(file).unwrap();
            for command in &tree.commands {
                if warnings.len() >= 128 {
                    break;
                }
                match &source[command.name.clone()] {
                    "data" => {
                        if let Some(id) = symbols::option(command, source, "id")
                            && !id.is_empty()
                            && !used.contains(&source[id.clone()])
                        {
                            let warning =
                                Diagnostic::error("F0702", file, id, "dataset is never used");
                            warnings.push(
                                warning.help(
                                    "Use the dataset in a chart, table or graph, or remove it.",
                                ),
                            );
                        }
                    }
                    "figure"
                        if (command.body.is_some()
                            || symbols::option(command, source, "caption").is_some())
                            && symbols::option(command, source, "alt").is_none() =>
                    {
                        let warning = Diagnostic::error(
                            "F0703",
                            file,
                            command.name.clone(),
                            "figure has no text alternative",
                        );
                        warnings.push(warning.help("Add an alt option describing the image."));
                    }
                    _ => {}
                }
            }
            // Only whitespace tokens in prose can be removed safely. Never
            // rewrite strings, code, data, math or literal examples.
            for token in &tree.tokens {
                if warnings.len() >= 128 {
                    break;
                }
                if token.kind == TokenKind::Text
                    && matches!(token.mode, Mode::Document | Mode::Inline)
                    && source[token.span.start..].starts_with("//")
                    && source[..token.span.start].ends_with([' ', '\t'])
                {
                    warnings.push(Diagnostic::error("F0704", file, token.span.start..token.span.start+2,
                        "these slashes and the text after them will be printed")
                        .help("Start a comment on its own line between blocks. Escape the first slash to keep both visible."));
                }
                if token.kind != TokenKind::Whitespace
                    || !matches!(token.mode, Mode::Document | Mode::Inline)
                    // A single space between words can't end a line.
                    || (token.span.len() == 1 && token.span.end < source.len())
                {
                    continue;
                }
                let mut start = token.span.start;
                for line in source[token.span.clone()].split_inclusive('\n') {
                    let body = line.trim_end_matches(['\r', '\n']);
                    let end = start + body.len();
                    let first = start + body.trim_end_matches([' ', '\t']).len();
                    if first < end && (line.ends_with('\n') || end == source.len()) {
                        warnings.push(
                            Diagnostic::error("F0701", file, first..end, "trailing whitespace")
                                .fix(file.span(first..end), ""),
                        );
                        if warnings.len() == 128 {
                            break;
                        }
                    }
                    start += line.len();
                }
            }
        }
        for d in &mut warnings {
            d.severity = Severity::Warning;
        }
        warnings.sort_by_key(|d| (d.primary.file, d.primary.range.start));
        warnings
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyze;
    #[test]
    fn whitespace_fixes_preserve_crlf_and_literal_text() {
        let src = "Café. \t\r\n@code { a  \n b }\n@literal { a  \n b }\nHello.  ";
        let a = analyze(src);
        let warnings = a.lint();
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        let mut fixed = src.to_owned();
        for d in warnings.iter().rev() {
            assert_eq!(d.code, "F0701");
            assert_eq!(d.severity, Severity::Warning);
            let edit = &d.fixes[0];
            fixed.replace_range(edit.span.range.clone(), &edit.replacement);
        }
        assert_eq!(
            fixed,
            "Café.\r\n@code { a  \n b }\n@literal { a  \n b }\nHello."
        );
        assert!(analyze(&fixed).lint().is_empty());
    }

    #[test]
    fn dataset_and_figure_advice_is_optional() {
        let source = r#"@data(id: sales) { Name | Total
A | 4 }
@figure("plot.svg") { Sales }"#;
        let a = analyze(source);
        assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
        assert_eq!(
            a.lint().iter().map(|d| d.code).collect::<Vec<_>>(),
            ["F0702", "F0703"]
        );
        let used = source.replace("\"plot.svg\"", "\"plot.svg\", alt: \"increasing sales\"")
            + "\n@table(data: sales, caption: \"Sales\")";
        assert!(analyze(&used).lint().is_empty());
    }
}
