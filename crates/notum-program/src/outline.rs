//! Late-bound outlines see labels produced by loops and component calls.
//! Native reference resolution still owns the numbers and link targets.
use super::{Error, Expansion, Result, source::MAX_BYTES};
use notum_diagnostics::FileId;
use notum_syntax::{Command, Mode};

fn option<'a>(text: &'a str, cmd: &Command, name: &str) -> Option<&'a str> {
    cmd.args.iter().find_map(|arg| {
        let key = &text[arg.name.clone()?];
        let value = (key == name).then(|| &text[arg.value.clone()])?;
        Some(
            value
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .unwrap_or(value),
        )
    })
}

fn group(name: &str) -> Option<usize> {
    match name {
        "chapter" | "appendix" | "section" | "subsection" | "subsubsection" => Some(0),
        "figure" | "panel" | "subfigure" | "chart" | "graph" | "plot" | "draw" => Some(1),
        "table" => Some(2),
        _ => None,
    }
}

/// Keep only a short, single-line plain text description. Never copy
/// markup, math delimiters, references or citations as executable source.
fn summary(title: &str) -> String {
    let mut text = String::new();
    let mut pending_space = false;
    let mut count = 0;
    let mut formula = false;
    for (at, c) in title.char_indices() {
        let price = c == '$'
            && !formula
            && (title[..at].ends_with('\\') || notum_syntax::shortcuts::price(&title[at..]));
        if c == '$' && !price {
            formula = !formula;
        }
        if c.is_whitespace() || c.is_control() {
            pending_space = !text.is_empty();
        } else if price || !"@{}*$[]\\".contains(c) {
            if count >= 95 {
                text.push('…');
                break;
            }
            if pending_space {
                text.push(' ');
                pending_space = false;
                count += 1;
            }
            if price {
                text.push('\\');
            }
            text.push(c);
            count += 1;
        }
    }
    text
}

struct Request {
    group: usize,
    depth: usize,
    pages: bool,
}

fn request(args: &str) -> std::result::Result<Request, &'static str> {
    let mut fields = super::style::parts(args, false);
    let group = match fields.next() {
        Some("sections") => 0,
        Some("figures") => 1,
        Some("tables") => 2,
        _ => return Err("expected sections, figures or tables in @outline"),
    };
    let mut depth = None;
    let mut pages = None;
    for field in fields {
        if group != 0 {
            return Err("only @outline(sections) accepts pages and depth");
        }
        let (key, value) = field
            .split_once(':')
            .ok_or("expected a named @outline option")?;
        match (key.trim(), value.trim()) {
            ("depth", _) if depth.is_some() => return Err("duplicate @outline depth"),
            ("pages", _) if pages.is_some() => return Err("duplicate @outline pages"),
            ("depth", n @ ("1" | "2" | "3")) => depth = n.parse().ok(),
            ("pages", "on" | "true") => pages = Some(true),
            ("pages", "off" | "false") => pages = Some(false),
            _ => return Err("expected pages: on / off or depth: 1 / 2 / 3 in @outline(sections)"),
        }
    }
    Ok(Request {
        group,
        depth: depth.unwrap_or(3),
        pages: pages.unwrap_or(false),
    })
}

pub(super) fn render(input: Expansion) -> Result<Expansion> {
    let src = &input.text;
    if !src.contains("@outline") {
        return Ok(input);
    }
    let tree = notum_syntax::parse(FileId(0), src);
    let mut headings = notum_syntax::shortcuts::HeadingIds::default();
    let mut requests = Vec::new();
    let mut entries: [String; 3] = Default::default();
    // Index each selection once. Many shallow outlines must not rescan
    // an arbitrarily large collection of excluded subheadings.
    let mut sections: [Vec<_>; 3] = Default::default();
    for cmd in &tree.commands {
        let name = &src[cmd.name.clone()];
        if name == "outline" {
            let fail = || {
                Error::new(
                    input.original_span(cmd.span.clone()),
                    "expected @outline(sections), @outline(figures) or @outline(tables) as a block",
                )
            };
            if cmd.body.is_some()
                || tree
                    .token_at(cmd.span.start)
                    .is_none_or(|t| t.mode != Mode::Document)
            {
                return Err(fail());
            }
            let args = cmd.arguments.clone().ok_or_else(fail)?;
            let selection = request(&src[args])
                .map_err(|msg| Error::new(input.original_span(cmd.span.clone()), msg))?;
            requests.push((cmd.span.clone(), selection));
            continue;
        }
        let panel_box = name == "box"
            && cmd
                .parent
                .is_some_and(|i| &src[tree.commands[i].name.clone()] == "panel");
        let Some(index) = group(if panel_box { "subfigure" } else { name }) else {
            continue;
        };
        let level = option(src, cmd, "level");
        let generated = headings.next_id(name, level);
        let Some(id) = option(src, cmd, "id").or(generated.as_deref()) else {
            continue;
        };
        // The strict parser diagnoses invalid labels at their definition.
        if id.is_empty()
            || id.len() > 512
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-.:".contains(&b))
        {
            continue;
        }
        let title = if index == 0 || name == "figure" {
            cmd.body
                .clone()
                .map(|r| &src[r])
                .or_else(|| option(src, cmd, "caption"))
        } else {
            option(src, cmd, "caption")
        };
        let title = title.unwrap_or_default();
        let title = if index == 0 {
            summary(&notum_syntax::shortcuts::heading_text(title))
        } else {
            summary(title)
        };
        let target = &mut entries[index];
        let start = target.len();
        target.push_str("@paragraph { @ref(\"");
        target.push_str(id);
        target.push_str("\")");
        if !title.is_empty() {
            target.push_str(" — ");
            target.push_str(&title);
        }
        target.push_str(" }\n");
        if index == 0 {
            let level: u8 = match (name, level) {
                ("chapter" | "appendix", _) => 0,
                ("subsection", _) | ("section", Some("2")) => 2,
                ("subsubsection", _) | ("section", Some("3")) => 3,
                _ => 1,
            };
            for selection in &mut sections[usize::from(level.saturating_sub(1))..] {
                selection.push((start..target.len(), level));
            }
        }
        if target.len() > MAX_BYTES {
            return Err(Error::new(
                input.original_span(cmd.span.clone()),
                "outline exceeds 16 MiB",
            ));
        }
    }
    if requests.is_empty() {
        return Ok(input);
    }
    let mut output = Expansion::default();
    output.original_len = input.original_len;
    let mut cursor = 0;
    for (range, selection) in requests {
        input.copy_into(cursor..range.start, &mut output)?;
        cursor = range.end;
        let origin = input.original_span(range);
        let text = &entries[selection.group];
        if selection.group == 0 && (selection.pages || selection.depth < 3) {
            for (entry, level) in &sections[selection.depth - 1] {
                if selection.pages {
                    output.paged_entries.push((output.text.len(), *level));
                }
                output.write(&text[entry.clone()], origin.clone(), false)?;
            }
        } else {
            output.write(text, origin, false)?;
        }
    }
    input.copy_into(cursor..src.len(), &mut output)?;
    Ok(output)
}
