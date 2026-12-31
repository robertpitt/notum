use notum_fonts::ShapeCache;
use notum_layout::{PageCache, ParagraphCache, typeset, typeset_mapped};
use notum_parser::parse_spanned;
use roxmltree::Document;
use std::path::Path;

const ALL: &str =
    "@theme(article) { code { frame: on, numbers: on, highlight: on, monospace: on } }\n";
const SAMPLE: &str =
    "~~~notum\n@table(caption: \"Tea\") {\n    Cup | Price\n    One | $2$ in all\n}\n~~~\n";

fn svg(source: &str) -> Vec<String> {
    typeset(
        parse_spanned(source).unwrap().paper,
        Path::new("."),
        Path::new(""),
    )
    .unwrap()
}

/// Logical text of each printed row. Joined runs leave their gap to the reader.
fn logical(page: &str) -> Vec<String> {
    Document::parse(page)
        .unwrap()
        .descendants()
        .filter(|n| n.attribute("data-kind") == Some("code"))
        .map(|row| {
            row.descendants()
                .filter_map(|n| n.attribute("data-logical"))
                .filter(|text| !text.is_empty())
                .collect::<Vec<_>>()
                .join("|")
        })
        .collect()
}

#[test]
fn a_language_hint_alone_changes_nothing() {
    let plain = svg("~~~\n@box { A }\n~~~");
    for hint in ["notum", "rust,ignore", "c++", "two words"] {
        assert_eq!(
            svg(&format!("~~~{hint}\n@box {{ A }}\n~~~")),
            plain,
            "{hint}"
        );
    }
}

#[test]
fn furniture_and_colour_stay_out_of_the_logical_source() {
    let page = &svg(&format!("{ALL}{SAMPLE}"))[0];
    let rows = logical(page);
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0], "@table|(|caption|:|\"Tea\"|) {");
    assert_eq!(rows[1], "    Cup | Price");
    assert_eq!(rows[3], "}");
    // Commands, strings, the default background and border.
    for color in ["#6228b1", "#006a57", "#f6f8fc", "#6e7c94"] {
        assert!(page.contains(color), "{color}");
    }
    // Four numbers are drawn, but none is part of the text.
    assert_eq!(page.matches(r#"data-logical="""#).count(), 4);
}

#[test]
fn only_notum_is_highlighted() {
    let page = &svg(&format!("{ALL}~~~sh\nnotum build \"a.notum\"\n~~~"))[0];
    assert!(page.contains("#6e7c94") && !page.contains("#006a57"));
}

#[test]
fn wrapped_rows_map_to_their_own_bytes_and_break_after_spaces() {
    let line = "one two three four five six seven eight nine ten eleven twelve";
    let src = format!(
        "@theme(article) {{ code {{ frame: on, numbers: on, monospace: on }} }}\n@page(custom, width: 75mm, height: 160mm, margin: 12mm)\n~~~\n{line}\n~~~"
    );
    let mut locations = Vec::new();
    let pages = typeset_mapped(
        parse_spanned(&src).unwrap().paper,
        Path::new("."),
        Path::new(""),
        None,
        None,
        Some((&src, &mut locations)),
    )
    .unwrap();
    let rows = logical(&pages[0]);
    assert!(rows.len() > 1);
    assert_eq!(rows.concat(), line);
    assert!(rows[..rows.len() - 1].iter().all(|r| r.ends_with(' ')));
    // The continuation has no second number.
    assert_eq!(pages[0].matches(r#"data-logical="""#).count(), 1);
    for (loc, row) in locations.iter().zip(&rows) {
        assert_eq!(&src[loc.span.clone()], row);
    }
}

#[test]
fn a_long_sample_continues_on_the_next_page_without_a_lone_row() {
    let body = "line\n".repeat(70);
    let pages = svg(&format!("{ALL}@page(A5)\n~~~\n{body}end\n~~~"));
    assert!(pages.len() > 1);
    let counts: Vec<_> = pages.iter().map(|p| logical(p).len()).collect();
    assert_eq!(counts.iter().sum::<usize>(), 71);
    assert!(counts.iter().all(|n| *n > 1));
}

#[test]
fn style_edits_and_undo_match_clean_builds() {
    let edits = [
        SAMPLE.to_owned(),
        format!("{ALL}{SAMPLE}"),
        format!("{ALL}{SAMPLE}").replace("frame: on", "frame: on, border: \"#2348E0\""),
        format!("{ALL}{SAMPLE}").replace("numbers: on", "numbers: off"),
        format!("{ALL}{SAMPLE}").replace("highlight: on", "highlight: off"),
        format!("{ALL}{SAMPLE}").replace("~~~notum", "~~~sh"),
        format!("{ALL}{SAMPLE}").replace("monospace: on", "size: 7pt, leading: 10pt"),
    ];
    let mut cache = PageCache::default();
    let mut shapes = ShapeCache::default();
    let mut paragraphs = ParagraphCache::default();
    let mut output = Vec::new();
    for input in edits.iter().chain(edits.iter().rev()) {
        let changes = cache
            .typeset(
                parse_spanned(input).unwrap().paper,
                Path::new("."),
                Path::new(""),
                &mut shapes,
                &mut paragraphs,
                None,
            )
            .unwrap();
        output.resize(changes.len(), String::new());
        for (slot, update) in output.iter_mut().zip(changes) {
            if let Some(page) = update {
                *slot = page;
            }
        }
        assert!(output == svg(input), "{input}");
    }
}
