//! Intern only the canonical glyph paths emitted by the native math renderer.
//! Keep the first definition in place. Each use still ends with the glyph ID
//! the PDF reader needs. Never rewrite document links or MathML node IDs.
use memchr::memmem::Finder;
use std::{collections::HashMap, sync::LazyLock};

const PATH: &str = r#"<path id="math-"#;
const USE: &str = r##"<use href="#math-"##;

// Reuse the same search tables across every fragment and path.
static USE_START: LazyLock<Finder<'static>> = LazyLock::new(|| Finder::new(USE));
static PATH_START: LazyLock<Finder<'static>> = LazyLock::new(|| Finder::new(PATH));
static DATA_START: LazyLock<Finder<'static>> = LazyLock::new(|| Finder::new("\" d=\""));
static DATA_END: LazyLock<Finder<'static>> = LazyLock::new(|| Finder::new("\"/>"));

#[derive(Default)]
pub(super) struct Outlines {
    paths: HashMap<(u16, String), String>,
}

impl Outlines {
    pub fn append(&mut self, fragment: &str, out: &mut String) {
        let mut aliases = HashMap::new();
        let mut tail = fragment;
        while let Some((before, after)) = split(tail, &PATH_START) {
            // Ignore user text, imported paths and any other path syntax.
            let Some((id, after_id)) = split(after, &DATA_START) else {
                break;
            };
            let Some((d, rest)) = split(after_id, &DATA_END) else {
                break;
            };
            let glyph = id.rsplit_once("-g").and_then(|(prefix, num)| {
                (prefix
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-'))
                .then(|| num.parse::<u16>().ok())
                .flatten()
            });
            let Some(glyph) = glyph else { break };
            references(before, &aliases, out);
            let first = self
                .paths
                .entry((glyph, d.into()))
                .or_insert_with(|| id.into());
            if first == id {
                out.push_str(PATH);
                out.push_str(&after[..after.len() - rest.len()]);
            } else {
                aliases.insert(id, first.clone());
            }
            tail = rest;
        }
        references(tail, &aliases, out);
    }
}

fn references(mut source: &str, aliases: &HashMap<&str, String>, out: &mut String) {
    if !aliases.is_empty() {
        while let Some((before, after)) = split(source, &USE_START) {
            let Some((id, tail)) = after.split_once('"') else {
                break;
            };
            out.push_str(before);
            out.push_str(USE);
            out.push_str(aliases.get(id).map_or(id, String::as_str));
            out.push('"');
            source = tail;
        }
    }
    out.push_str(source);
}

fn split<'a>(s: &'a str, delimiter: &Finder<'_>) -> Option<(&'a str, &'a str)> {
    let at = delimiter.find(s.as_bytes())?;
    Some((&s[..at], &s[at + delimiter.needle().len()..]))
}

// region:    --- Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_outlines_append_repeated_math_glyph() {
        // -- Setup & Fixtures
        let mut paths = Outlines::default();
        let mut out = String::new();
        let original = r#"<path id="math-a-g5" d="M0 0Z"/>"#;
        let duplicate = r##"λ<path id="math-b-g5" d="M0 0Z"/><use href="#math-b-g5"/>"##;
        let other = r##"<path id="math-c-g5" d="M1 1Z"/><a href="#math-b-g5"/>"##;

        // -- Exec
        paths.append(original, &mut out);
        paths.append(&format!("{duplicate}{other}"), &mut out);

        // -- Check
        assert_eq!(
            out,
            format!(r##"{original}λ<use href="#math-a-g5"/>{other}"##)
        );
    }
}
// endregion: --- Tests
