//! Visual defaults expressed in the same role grammar as a manuscript.
//! Article uses the base typography without additional rules.

pub(super) fn roles(name: &str) -> Option<&'static str> {
    match name {
        "report" => Some(REPORT),
        "book" => Some(BOOK),
        "letter" => Some(LETTER),
        "slides" => Some(SLIDES),
        _ => None,
    }
}

const REPORT: &str = r##"
    page { font: pagella, math_font: pagella, margin: 25mm, link_color: "#174AA1" }
    title { size: 30pt, leading: 36pt, color: "#142F51", space_after: 7pt }
    author { size: 11pt, leading: 16pt, face: bold, color: "#174AA1", space_after: 14pt }
    abstract { size: 13pt, leading: 19pt, color: "#254369", space_after: 18pt }
    chapter { size: 24pt, leading: 30pt, color: "#142F51", space_after: 12pt }
    appendix { size: 24pt, leading: 30pt, color: "#142F51", space_after: 12pt }
    section { size: 18pt, leading: 23pt, color: "#174AA1", space_after: 6pt }
    subsection { size: 13pt, leading: 18pt, color: "#142F51", space_after: 4pt }
    subsubsection { size: 11pt, leading: 15pt, color: "#142F51" }
    paragraph { size: 11pt, leading: 16pt, space_after: 8pt, color: "#17293E" }
    table {
        rules: none, stripe: on, padding: 6pt
        header { fill: "#193D6A", color: white, face: bold }
        cell { color: "#17293E" }
    }
    code { monospace: on, size: 10pt, leading: 14pt, color: "#142F51" }
"##;

const BOOK: &str = r##"
    page { paper: A5, font: pagella, math_font: pagella, margin: 19mm, link_color: "#773A27" }
    title { size: 24pt, leading: 31pt, face: regular, space_after: 7pt }
    author { size: 11pt, leading: 15pt, face: italic, space_after: 14pt }
    abstract { size: 10pt, leading: 14pt, face: italic, inset: 12pt, space_after: 9pt }
    chapter { size: 22pt, leading: 29pt, face: regular, color: "#773A27", space_after: 18pt }
    appendix { size: 22pt, leading: 29pt, face: regular, color: "#773A27", space_after: 18pt }
    section { size: 15pt, leading: 20pt, face: regular, color: "#773A27", space_after: 5pt }
    subsection { size: 12pt, leading: 16pt, face: italic, space_after: 4pt }
    subsubsection { size: 10.5pt, leading: 14pt, face: italic }
    paragraph { size: 10.5pt, leading: 14pt, widows: 2, orphans: 2 }
    table { rules: header, padding: 3pt, header { face: italic, color: "#773A27" } }
    code { monospace: on, size: 9pt, leading: 11pt }
"##;

const LETTER: &str = r##"
    page { margin: 25mm, font: pagella, math_font: pagella, link_color: "#214957", footer_center: off }
    title { size: 18pt, leading: 24pt, face: bold, color: "#214957", space_after: 8pt }
    author { size: 11pt, leading: 16pt, color: "#303B40", space_after: 18pt }
    section { size: 13pt, leading: 18pt, color: "#214957", space_after: 6pt }
    paragraph { text_align: left, size: 11pt, leading: 16pt, space_after: 10pt, color: "#202B30", widows: 2, orphans: 2 }
    table { rules: header, padding: 4pt, header { color: "#214957", face: bold } }
"##;

const SLIDES: &str = r##"
    page { paper: custom, width: 224mm, height: 126mm, margin: 11mm, font: pagella, math_font: pagella, link_color: "#114C9B", footer_center: off }
    title { size: 32pt, leading: 39pt, face: bold, color: "#102E4A", space_after: 10pt }
    author { size: 16pt, leading: 21pt, color: "#006861", space_after: 14pt }
    abstract { size: 19pt, leading: 26pt, inset: 0pt, space_after: 12pt }
    chapter { size: 29pt, leading: 36pt, color: "#102E4A", space_after: 12pt }
    appendix { size: 29pt, leading: 36pt, color: "#102E4A", space_after: 12pt }
    section { size: 25pt, leading: 31pt, color: "#006861", space_after: 12pt }
    subsection { size: 21pt, leading: 26pt, color: "#102E4A", space_after: 8pt }
    subsubsection { size: 18pt, leading: 23pt, color: "#102E4A", space_after: 6pt }
    paragraph { size: 18pt, leading: 25pt, text_align: left, space_after: 10pt }
    theorem { size: 18pt, leading: 25pt, space_after: 10pt }
    equation { size: 22pt, tag_size: 14pt, space_before: 6pt, space_after: 10pt }
    code { monospace: on, size: 15pt, leading: 20pt, space_after: 8pt }
    table { rules: rows, padding: 6pt, header { fill: "#102E4A", color: white, face: bold } }
"##;
