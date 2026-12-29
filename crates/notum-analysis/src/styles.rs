//! Style declarations are erased by evaluation. Resolve authored selections
//! before returning the analysis, even for a partially written revision.
use super::{Analysis, Reference, Span, Symbol, SymbolKind};
use notum_syntax::Tree;
use std::{collections::HashMap, ops::Range};

impl Analysis {
    pub(super) fn link_styles(&mut self, src: &str, origin: impl Fn(Range<usize>) -> Span) {
        if !src.contains("@style") && !src.contains("@template") && !src.contains("@master") {
            return;
        }
        let merged;
        let tree = if self.files.source(notum_diagnostics::FileId(0)) == Some(src) {
            &self.trees[0]
        } else {
            merged = notum_syntax::parse(notum_diagnostics::FileId(0), src);
            &merged
        };
        let mut names = HashMap::new();
        let range = |part: &str| {
            let start = part.as_ptr() as usize - src.as_ptr() as usize;
            start..start + part.len()
        };
        for cmd in &tree.commands {
            let label = &src[cmd.name.clone()];
            let declaration = matches!(label, "style" | "template" | "master");
            // Resolve a parent before binding the new name. An inner rule may
            // extend an identically named declaration from its enclosing scope.
            let mut link = |key: &str| {
                if key.is_empty() || key.len() > 64 {
                    return;
                }
                if let Some(target) = nearest(key, &names, tree, cmd.parent) {
                    self.references.push(Reference {
                        name: key.into(),
                        kind: SymbolKind::Style,
                        span: origin(range(key)),
                        target: Some(target),
                        scope: None,
                        owner: None,
                    });
                }
            };
            for arg in &cmd.args {
                let Some(key) = &arg.name else { continue };
                let raw = &src[arg.value.clone()];
                match &src[key.clone()] {
                    "extends" if declaration => link(raw),
                    "template" | "master" => link(raw),
                    "style" if label != "bibliography" => {
                        for name in raw.trim_matches(['[', ']']).split(',').take(32) {
                            link(name.trim());
                        }
                    }
                    _ => {}
                }
            }
            if declaration {
                if matches!(label, "template" | "style")
                    && let Some(body) = &cmd.body
                {
                    for field in notum_syntax::program::fields(&src[body.clone()], true) {
                        if let Some((key, value)) = field.split_once(':')
                            && key.trim() == "paragraph"
                        {
                            link(value.trim());
                        }
                    }
                }
                let Some(arg) = cmd.args.iter().find(|arg| {
                    arg.name
                        .as_ref()
                        .is_none_or(|key| &src[key.clone()] == "name")
                }) else {
                    continue;
                };
                let name = &src[arg.value.clone()];
                if !notum_schema::is_drawing_name(name) {
                    continue;
                }
                let span = origin(range(name));
                names.insert((cmd.parent, name), span.clone());
                let end = cmd
                    .parent
                    .and_then(|i| tree.commands[i].body.as_ref())
                    .map_or(src.len(), |b| b.end);
                self.symbols.push(Symbol {
                    name: name.into(),
                    kind: SymbolKind::Style,
                    span,
                    scope: Some(origin(cmd.span.end..end.max(cmd.span.end))),
                    owner: None,
                });
            }
            if self.symbols.len() + self.references.len() >= 65536 {
                break;
            }
        }
    }
}

fn nearest(
    name: &str,
    names: &HashMap<(Option<usize>, &str), Span>,
    tree: &Tree,
    mut parent: Option<usize>,
) -> Option<Span> {
    loop {
        if let Some(span) = names.get(&(parent, name)) {
            return Some(span.clone());
        }
        parent = tree.commands[parent?].parent;
    }
}

/// A summary of the actual expanded visual options, excluding content,
/// paths and asset data. Bound retained strings even on malformed revisions.
pub(super) fn collect_settings(
    file: notum_diagnostics::FileId,
    source: &str,
    tree: &Tree,
    settings: &mut Vec<(Span, String)>,
) {
    for cmd in &tree.commands {
        if settings.len() >= 32768 {
            break;
        }
        let name = &source[cmd.name.clone()];
        if !matches!(
            name,
            "title"
                | "author"
                | "abstract"
                | "paragraph"
                | "chapter"
                | "appendix"
                | "section"
                | "subsection"
                | "subsubsection"
                | "table"
                | "figure"
                | "draw"
                | "plot"
                | "chart"
                | "graph"
        ) {
            continue;
        }
        let mut values = String::new();
        for arg in &cmd.args {
            let Some(key) = arg.name.as_ref().map(|r| &source[r.clone()]) else {
                continue;
            };
            if arg.value.len() > 128 || !notum_schema::is_visual_property(key) {
                continue;
            }
            if values.len() + key.len() + arg.value.len() > 512 {
                break;
            }
            if !values.is_empty() {
                values.push('\n');
            }
            values.push_str(key);
            values.push_str("  ");
            values.push_str(&source[arg.value.clone()]);
        }
        if !values.is_empty() {
            settings.push((file.span(cmd.span.clone()), values));
        }
    }
}

impl Analysis {
    /// Visual options after the theme, scoped defaults, styles and local
    /// overrides are applied. Absent properties use renderer defaults.
    pub fn style_at(&self, file: notum_diagnostics::FileId, byte: usize) -> Option<&str> {
        self.settings
            .iter()
            .filter(|(s, _)| s.file == file && s.range.contains(&byte))
            .min_by_key(|(s, _)| s.range.len())
            .map(|(_, v)| v.as_str())
    }
}

#[test]
fn inspect_expanded_overrides_at_an_authored_byte() {
    let source = "@style(red) {color: red, size: 12pt}\n@with(face: bold) {\n@paragraph(style: red, size: 14pt) { Café }\n}";
    let a = crate::analyze(source);
    let fields = a
        .style_at(notum_diagnostics::FileId(0), source.find('é').unwrap())
        .unwrap();
    for expected in ["color  red", "size  14pt", "face  bold"] {
        assert!(fields.contains(expected), "{fields}");
    }
    assert!(!fields.contains("12pt"));
}
