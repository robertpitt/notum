//! Searchable outline and line navigation shared by both desktop editors.
use notum_analysis::Analysis;
use notum_diagnostics::{Encoding, FileId, Position, Span};
const ROOT: FileId = FileId(0);

#[derive(Clone)]
pub struct Item {
    pub target: Span,
    pub label: String,
    pub location: String,
    pub search: String,
    pub heading: bool,
}

pub fn excerpt(text: &str) -> String {
    let mut chars = text.chars();
    let prefix: String = chars.by_ref().take(120).collect();
    let mut label = prefix.split_whitespace().collect::<Vec<_>>().join(" ");
    if chars.next().is_some() {
        label.push('…');
    }
    label
}

pub fn outline(analysis: &Analysis) -> Vec<Item> {
    let mut items = Vec::new();
    let files = &analysis.files;
    for (file, tree) in files.ids().zip(&analysis.trees) {
        let source = files.source(file).unwrap();
        let prefix = if file == ROOT {
            String::new()
        } else {
            format!("{}:", files.path(file).unwrap().display())
        };
        let first = items.len();
        for (at, name, title) in analysis.markdown_headings(file) {
            let line = files.position(file, at, Encoding::Utf8).unwrap().line + 1;
            let label = format!("{name}    {}", excerpt(title));
            items.push(Item {
                target: file.span(at..at),
                search: format!("{label} {prefix}").to_lowercase(),
                location: format!("{prefix}{line}"),
                label,
                heading: true,
            });
        }
        for command in &tree.commands {
            let name = &source[command.name.clone()];
            let arg = |key: &str| {
                let arg = command
                    .args
                    .iter()
                    .find(|a| a.name.as_ref().is_some_and(|r| &source[r.clone()] == key))?;
                Some(source[arg.value.clone()].trim_matches('"'))
            };
            let body = || command.body.as_ref().map(|r| &source[r.clone()]);
            let (heading, title) = match name {
                "title" | "chapter" | "appendix" | "section" | "subsection" | "subsubsection" => {
                    (true, body())
                }
                "abstract" | "index" | "bibliography" => (true, None),
                "figure" | "theorem" => (false, body()),
                "chart" | "graph" | "draw" | "plot" | "table" | "panel" | "subfigure" => {
                    (false, arg("caption"))
                }
                "equation" => (false, arg("tag")),
                _ => continue,
            };
            let title = title.map(excerpt).unwrap_or_default();
            let id = arg("id").map(excerpt).unwrap_or_default();
            if !heading && title.is_empty() && id.is_empty() {
                continue;
            }
            let at = command.span.start;
            let line = files.position(file, at, Encoding::Utf8).unwrap().line + 1;
            let location = format!("{prefix}{line}");
            let label = format!("{name}    {title}   {id}");
            items.push(Item {
                target: file.span(at..at),
                search: format!("{label} {prefix}").to_lowercase(),
                location,
                label,
                heading,
            });
        }
        items[first..].sort_by_key(|item| item.target.range.start);
    }
    items
}

pub fn destination(analysis: &Analysis, input: &str) -> Option<(Span, String)> {
    let (line, column) = input.split_once(':').unwrap_or((input, "1"));
    let position = Position {
        line: line.parse::<usize>().ok()?.checked_sub(1)?,
        column: column.parse::<usize>().ok()?.checked_sub(1)?,
    };
    let at = analysis.files.offset(ROOT, position, Encoding::Scalar)?;
    let text = excerpt(analysis.files.line(ROOT, position.line)?);
    Some((ROOT.span(at..at), format!("Go to {input}    {text}")))
}
