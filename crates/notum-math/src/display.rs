use super::{Result, math};
use notum_math_syntax::{Element, Kind, Tree};
use roxmltree::Document;
use std::fmt::Write;
use ttf_parser::Face;
// Lay out a display at the requested size.
#[derive(Clone)]
pub struct Formula {
    pub ink: notum_page::Drawing,
    pub w: f64,
    pub up: f64,
    pub down: f64,
    pub svg: String,
    pub text: String,
    mathml: String,
}
pub fn display(font: &[u8], source: &str, em: f64) -> Result<Formula> {
    fit(font, source, em, None)
}

impl Formula {
    pub fn width(&self) -> f64 {
        self.w
    }
    pub fn height(&self) -> f64 {
        self.up + self.down
    }
    pub fn baseline(&self) -> f64 {
        self.up
    }
    pub fn mathml(&self) -> &str {
        &self.mathml
    }
    /// Wrap the reusable fragment in its own viewport, leaving a small ink margin.
    pub fn standalone_svg(&self) -> String {
        let pad = (self.height() * 0.1).max(2.);
        let w = self.w + 2. * pad;
        let h = self.height() + 2. * pad;
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}pt" height="{h}pt" viewBox="-{pad} -{pad} {w} {h}">{}</svg>"#,
            self.svg
        )
    }
}

pub(super) fn fit(font: &[u8], source: &str, em: f64, width: Option<f64>) -> Result<Formula> {
    if width.is_some_and(|w| !w.is_finite() || w <= 0.) {
        return Err(crate::TooWide.into());
    }
    if source.len() > 8 << 20 || !em.is_finite() || !(0.01..=4096.).contains(&em) {
        return Err("invalid math size or input".into());
    }
    let doc = Document::parse(source)?;

    let expr = doc.root_element();
    if !expr.has_tag_name("math") || expr.range() != (0..source.len()) {
        return Err("expected one math root".into());
    }
    for node in expr.descendants().filter(|n| n.is_element()) {
        for attr in ["minsize", "maxsize", "width", "voffset"] {
            if let Some(size) = node.attribute(attr) {
                let value = size
                    .trim_end_matches("em")
                    .trim_end_matches("ex")
                    .trim_end_matches("pt")
                    .parse::<f64>()?;
                if !value.is_finite() || value.abs() > 4096. {
                    return Err("invalid math dimension".into());
                }
            }
        }
        if node.ancestors().take(258).count() > 256
            || node.attributes().any(|a| {
                !matches!(
                    a.name(),
                    "id" | "lspace"
                        | "rspace"
                        | "display"
                        | "data-tag"
                        | "data-tag-star"
                        | "data-diagram"
                        | "data-arrow-width"
                        | "data-from"
                        | "data-to"
                        | "data-label-side"
                        | "data-tex-class"
                        | "data-array-stretch"
                        | "data-array-padding"
                        | "columnspan"
                        | "frame"
                        | "data-frame"
                        | "data-parbox"
                        | "data-double-columnlines"
                        | "data-double-rowlines"
                        | "data-small-caps"
                        | "data-italic-correction"
                        | "voffset"
                        | "mathsize"
                        | "mathcolor"
                        | "width"
                        | "height"
                        | "depth"
                        | "form"
                        | "mathvariant"
                        | "displaystyle"
                        | "scriptlevel"
                        | "minsize"
                        | "maxsize"
                        | "fence"
                        | "stretchy"
                        | "accent"
                        | "accentunder"
                        | "movablelimits"
                        | "linethickness"
                        | "columnalign"
                        | "columnspacing"
                        | "columnlines"
                        | "data-unnumbered"
                        | "rowlines"
                        | "rowspacing"
                        | "notation"
                        | "separator"
                        | "largeop"
                )
            })
        {
            return Err("unexpected math attributes or depth".into());
        }
    }
    fn read(n: roxmltree::Node) -> Result<Element> {
        if n.tag_name().namespace() != Some("http://www.w3.org/1998/Math/MathML") {
            return Err("expected MathML namespace".into());
        }
        Ok(Element {
            kind: Kind::from_name(n.tag_name().name())?,
            environment: None,
            id: n.attribute("id").ok_or("missing ID")?.to_owned(),
            attributes: n
                .attributes()
                .filter(|a| a.name() != "id")
                .map(|a| (a.name().to_owned(), a.value().to_owned()))
                .collect(),
            value: n.text().map(str::to_owned),
            children: n
                .children()
                .filter(|n| n.is_element())
                .map(read)
                .collect::<Result<_>>()?,
        })
    }
    render(font, &read(expr)?, source, em, width)
}

pub fn from_tree(font: &[u8], tree: &Tree, em: f64, width: Option<f64>) -> Result<Formula> {
    if width.is_some_and(|w| !w.is_finite() || w <= 0.) {
        return Err(crate::TooWide.into());
    }
    if tree.mathml().len() > 8 << 20 || !em.is_finite() || !(0.01..=4096.).contains(&em) {
        return Err("invalid math size or input".into());
    }
    render(font, tree.root(), tree.mathml(), em, width)
}

fn render(
    font: &[u8],
    expr: &Element,
    source: &str,
    em: f64,
    width: Option<f64>,
) -> Result<Formula> {
    let face = Face::parse(font, 0)?;
    let prefix = expr.attribute("id").ok_or("missing formula ID")?;
    let (frame, defs) = math::layout(face, expr, em, width)?;
    // Allow space for each path's wrapper and its qualified references.
    let paths = defs.values().map(|g| g.path.len() + 64).sum::<usize>();
    let mut svg = String::with_capacity(source.len() + paths + frame.svg.len() + 128);
    write!(svg, "<metadata>{source}</metadata><defs>")?;
    for (id, glyph) in defs {
        write!(svg, r#"<path id="{prefix}-g{id}" d="{}"/>"#, glyph.path)?;
    }
    write!(svg, r#"</defs><g transform="translate(0 {})">"#, frame.up)?;
    // Qualify references directly in the final buffer. The frame can contain
    // many occurrences of the same glyph at different script sizes.
    for (index, chunk) in frame.svg.split("#g").enumerate() {
        if index > 0 {
            svg.push('#');
            svg.push_str(prefix);
            svg.push_str("-g");
        }
        svg.push_str(chunk);
    }
    svg.push_str("</g>");
    fn plain(node: &Element, out: &mut String, display: bool) {
        let (start, between, end) = if display {
            notum_page::formula_delimiters(node.kind.name(), node.attribute("linethickness"))
        } else {
            ("", "", "")
        };
        out.push_str(start);
        if let Some(text) = node.text() {
            out.push_str(text)
        }
        for (index, child) in node.children.iter().enumerate() {
            if index != 0 {
                out.push_str(between);
            }
            plain(child, out, display);
        }
        out.push_str(end);
    }
    let mut text = String::new();
    plain(expr, &mut text, expr.attribute("display") != Some("inline"));
    let mut ink = notum_page::Drawing::default();
    ink.put(0., frame.up, frame.ink);
    Ok(Formula {
        mathml: source.to_owned(),
        ink,
        w: frame.w,
        up: frame.up,
        down: frame.down,
        svg,
        text,
    })
}

#[cfg(test)]
#[path = "math_tests.rs"]
mod tests;
