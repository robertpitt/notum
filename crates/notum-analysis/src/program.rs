//! Check the virtual revision once. Keep authored trees for cursor queries,
//! and return all locations (including suggestions) in the caller's files.
use super::{Analysis, Diagnostic, Range, Span, math, symbols};
use notum_program::{Error, Expansion};

impl Analysis {
    pub(super) fn program(
        &mut self,
        source: &str,
        expansion: Result<std::sync::Arc<Expansion>, Error>,
        verified: bool,
        origin: impl Fn(Range<usize>) -> Span,
    ) {
        self.expanded_analysis(expansion, verified, &origin);
        self.link_styles(source, origin);
    }

    fn expanded_analysis(
        &mut self,
        expansion: Result<std::sync::Arc<Expansion>, Error>,
        verified: bool,
        origin: impl Fn(Range<usize>) -> Span,
    ) {
        let expanded = match expansion {
            Ok(text) => text,
            Err(e) => {
                // Editing an unfinished header must not discard earlier names.
                // Index recoverable declarations, but keep the expansion error
                // as the only diagnostic for the unfinished revision.
                for file in self.files.ids() {
                    let source = self.files.source(file).unwrap();
                    let tree = &self.trees[file.0];
                    for range in notum_program::recover_labels(source, tree) {
                        self.symbols.push(super::Symbol {
                            name: source[range.clone()].to_owned(),
                            kind: super::SymbolKind::Label,
                            span: file.span(range),
                            scope: None,
                            owner: Some("section".into()),
                        });
                    }
                    symbols::collect(
                        tree,
                        source,
                        file,
                        &mut self.symbols,
                        &mut self.references,
                        &mut Vec::new(),
                    );
                }
                let s = origin(e.span);
                self.diagnostics
                    .push(Diagnostic::error("F0901", s.file, s.range, e.message));
                return;
            }
        };
        let text = &expanded.text;
        let mut generated = Analysis::default();
        let root = generated.files.add("expanded.notum", text);
        // Conservative program detection can yield the original text. The
        // tree then has exactly the same byte positions and root file ID.
        let unchanged = self.files.source(root) == Some(text);
        generated.trees.push(if unchanged {
            std::mem::take(&mut self.trees[root.0])
        } else {
            notum_syntax::parse(root, text).into()
        });
        // Imported bibliography and CSV definitions keep their real file IDs.
        generated.symbols = std::mem::take(&mut self.symbols);
        generated.finish();
        symbols::link_math(&mut generated);
        if !verified && let Err(error) = notum_parser::parse_expanded(text) {
            math::recover(root, text, &generated.trees[0], &mut generated.diagnostics);
            generated.strict_error(root, error.span, error.message);
        }
        if unchanged {
            self.trees[root.0] = std::mem::take(&mut generated.trees[root.0]);
        }
        let update = |s: &mut Span| {
            if s.file == root {
                *s = origin(expanded.original_span(s.range.clone()));
            }
        };
        self.settings = generated.settings;
        for (span, _) in &mut self.settings {
            update(span);
        }
        for s in &mut generated.symbols {
            update(&mut s.span);
            if let Some(scope) = &mut s.scope {
                update(scope);
            }
        }
        for r in &mut generated.references {
            update(&mut r.span);
            if let Some(target) = &mut r.target {
                update(target);
            }
            if let Some(scope) = &mut r.scope {
                update(scope);
            }
        }
        self.references = generated.references;
        self.symbols = generated.symbols;
        for mut d in generated.diagnostics {
            update(&mut d.primary);
            for l in &mut d.related {
                update(&mut l.span);
            }
            d.fixes.retain_mut(|f| {
                let before = generated.files.slice(&f.span);
                update(&mut f.span);
                before.is_some() && before == self.files.slice(&f.span)
            });
            self.diagnostics.push(d);
        }
        self.diagnostics
            .sort_by_key(|d| (d.primary.file, d.primary.range.start));
        self.diagnostics.dedup();
        self.diagnostics.truncate(128);
    }
}
