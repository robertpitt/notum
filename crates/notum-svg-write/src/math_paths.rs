//! Intern only the canonical glyph paths emitted by the native math renderer.
//! Keep the first definition in place. Each use still ends with the glyph ID
//! the PDF reader needs. Never rewrite document links or MathML node IDs.
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Outlines {
    paths: HashMap<(u16, String), String>,
}

impl Outlines {
    pub fn append(&mut self, fragment: &str, out: &mut String) {
        const PATH: &str = r#"<path id="math-"#;
        const USE: &str = r##"<use href="#math-"##;
        if memchr::memmem::find(fragment.as_bytes(), PATH.as_bytes()).is_none() {
            out.push_str(fragment);
            return;
        }
        let mut aliases = HashMap::new();
        let mut tail = fragment;
        while let Some((before, after)) = tail.split_once(PATH) {
            // Ignore user text, imported paths and any other path syntax.
            let Some((id, after_id)) = after.split_once("\" d=\"") else {
                break;
            };
            let Some((d, rest)) = after_id.split_once("\"/>") else {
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

        fn references(mut source: &str, aliases: &HashMap<&str, String>, out: &mut String) {
            if !aliases.is_empty() {
                while let Some((before, after)) = source.split_once(USE) {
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
    }
}
