//! Bounded project-relative reads shared by page and semantic exporters.
#![forbid(unsafe_code)]
mod settings;
pub use settings::BuildRequest;
mod archive;
pub use archive::StoredZip;
mod fonts;
pub use fonts::{ProjectFonts, is_project_family};
mod mount;
pub use mount::Mount;
mod package;
mod track;
pub use package::{MAX_PACKAGE, MAX_PACKAGE_BYTES, MAX_PACKAGE_FILES, Package, pack, unpack};
use std::{
    error::Error,
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
    sync::OnceLock,
};
pub use track::{track, track_inputs};
type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub const MAX_SOURCE: usize = 16 << 20;
const MAX_IMAGE: usize = 12 << 20;
const MAX_VECTOR: usize = 1 << 20;
const MAX_BIB: usize = 4 << 20;
const PNG: &str = "data:image/png;base64,";
const SVG: &str = "data:image/svg+xml;base64,";

pub struct Figure {
    pub width: f64,
    pub height: f64,
    pub artwork: Artwork,
}

pub enum Artwork {
    /// Fixed-page SVG has text converted to paths. HTML uses the original URI.
    Svg { drawing: String, uri: String },
    Png {
        image: notum_page::Png,
        uri: OnceLock<String>,
    },
}

impl Figure {
    /// Encode the PNG only for consumers that embed it as text.
    pub fn uri(&self) -> &str {
        match &self.artwork {
            Artwork::Svg { uri, .. } => uri,
            Artwork::Png { image, uri } => uri.get_or_init(|| data_uri(PNG, image.bytes())),
        }
    }
}

fn data_uri(prefix: &str, bytes: &[u8]) -> String {
    let mut uri = String::with_capacity(prefix.len() + bytes.len().div_ceil(3) * 4);
    uri.push_str(prefix);
    notum_base64::encode_into(bytes, &mut uri);
    uri
}

fn read(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let meta = fs::metadata(path)?;
    if !meta.is_file() || meta.len() > limit as u64 {
        return Err(format!("expected a regular file up to {limit} bytes").into());
    }
    let mut data = Vec::with_capacity(meta.len() as usize);
    fs::File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut data)?;
    if data.len() > limit {
        return Err("file grew beyond size limit".into());
    }
    track::record(path);
    Ok(data)
}

/// Select the grammar before interpreting any content or dependencies.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    #[default]
    Notum,
    Markdown,
}

impl SourceKind {
    pub fn for_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()? {
            "notum" => Some(Self::Notum),
            ext if ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown") => {
                Some(Self::Markdown)
            }
            _ => None,
        }
    }
}

pub fn source(path: &Path) -> Result<String> {
    if SourceKind::for_path(path).is_none() {
        return Err("expected raw .notum, .md or .markdown source".into());
    }
    Ok(String::from_utf8(read(path, MAX_SOURCE)?).map_err(|_| "source must be UTF-8")?)
}

/// Probe optional Markdown artwork using the same path policy as figure().
pub fn has_project_file(dir: &Path, name: &str) -> bool {
    if let Some(mount) = mount::lookup(dir) {
        return mount.file(name, usize::MAX).is_ok();
    }
    project_path(dir, name).is_ok_and(|path| path.is_file())
}

fn project(dir: &Path, name: &str, limit: usize) -> Result<Vec<u8>> {
    if let Some(mount) = mount::lookup(dir) {
        let bytes = mount.file(name, limit)?;
        track::record(&dir.join(name));
        return Ok(bytes.to_vec());
    }
    read(&project_path(dir, name)?, limit)
}

fn relative_path(name: &str) -> Result<&Path> {
    let relative = Path::new(name);
    if name.is_empty()
        || name.contains(['\\', ':'])
        || !relative
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
    {
        return Err("expected a project-relative asset path".into());
    }
    Ok(relative)
}

fn project_path(dir: &Path, name: &str) -> Result<PathBuf> {
    let relative = relative_path(name)?;
    let mut path = dir.to_owned();
    for part in relative.components() {
        path.push(part);
        if path
            .symlink_metadata()
            .inspect_err(|_| track::probe(&path))
            .map_err(|e| format!("{name}: {e}"))?
            .is_symlink()
        {
            track::probe(&path);
            return Err(format!("symlink in asset path {name}").into());
        }
    }
    track::probe(&path);
    Ok(path)
}

pub fn bibliography(dir: &Path, name: &str) -> Result<String> {
    if !name.ends_with(".bib") {
        return Err("expected .bib file".into());
    }
    Ok(String::from_utf8(project(dir, name, MAX_BIB)?)?)
}

pub fn figure(dir: &Path, name: &str) -> Result<Figure> {
    figure_with_budget(dir, name, &mut 0)
}

fn sniff_svg(dir: &Path, name: &str) -> Result<bool> {
    if let Some(mount) = mount::lookup(dir) {
        return Ok(!mount
            .file(name, MAX_IMAGE)?
            .starts_with(b"\x89PNG\r\n\x1a\n"));
    }
    let path = project_path(dir, name)?;
    if !path.is_file() {
        return Err("expected a regular image file".into());
    }
    let mut signature = [0u8; 8];
    fs::File::open(path)?.read_exact(&mut signature)?;
    Ok(signature != *b"\x89PNG\r\n\x1a\n")
}

/// Retain the decoded pixels from validation while the document budget allows.
/// The byte and dimension limits apply independently to every input.
pub fn figure_with_budget(dir: &Path, name: &str, remaining: &mut usize) -> Result<Figure> {
    let vector = if name.starts_with(SVG) || name.ends_with(".svg") {
        true
    } else if name.starts_with(PNG) || name.ends_with(".png") {
        false
    } else if Path::new(name).extension().is_none() {
        // Sniff only the signature. The bounded read and full format validation
        // below still apply, even if the file changes between the two reads.
        sniff_svg(dir, name)?
    } else {
        return Err("expected a PNG or SVG figure".into());
    };
    let (prefix, limit) = if vector {
        (SVG, MAX_VECTOR)
    } else {
        (PNG, MAX_IMAGE)
    };
    let bytes = if let Some(data) = name.strip_prefix(prefix) {
        if data.len() > limit.div_ceil(3) * 4 {
            return Err("oversized inline figure".into());
        }
        notum_base64::decode(data).map_err(|_| "invalid inline figure encoding")?
    } else {
        project(dir, name, limit)?
    };
    if bytes.len() > limit {
        return Err("figure exceeds size limit".into());
    }
    let (width, height, artwork) = if vector {
        let (w, h, drawing) = drawing(std::str::from_utf8(&bytes)?)?;
        (
            w,
            h,
            Artwork::Svg {
                drawing,
                uri: data_uri(SVG, &bytes),
            },
        )
    } else {
        png(bytes, remaining)?
    };
    Ok(Figure {
        width,
        height,
        artwork,
    })
}

fn png(bytes: Vec<u8>, remaining: &mut usize) -> Result<(f64, f64, Artwork)> {
    if bytes.len() < 24 || !bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
        return Err("invalid PNG header".into());
    }
    let w = u32::from_be_bytes(bytes[16..20].try_into()?);
    let h = u32::from_be_bytes(bytes[20..24].try_into()?);
    if w == 0 || h == 0 || w > 16384 || h > 16384 || u64::from(w) * u64::from(h) > 16_777_216 {
        return Err("invalid or oversized PNG dimensions".into());
    }
    let png = notum_page::Png::decode(bytes, remaining).map_err(|e| format!("invalid PNG: {e}"))?;
    Ok((
        w.into(),
        h.into(),
        Artwork::Png {
            image: png,
            uri: OnceLock::new(),
        },
    ))
}

// Only accept simple self-contained geometry. Reject references, active content,
// namespaces other than SVG and unbounded dimensions before any renderer sees it.
fn drawing(src: &str) -> Result<(f64, f64, String)> {
    use std::fmt::Write;
    use ttf_parser::Face;
    if src.contains("<!") || src.contains("<?") {
        return Err("unsupported SVG declaration".into());
    }
    let xml = roxmltree::Document::parse_with_options(
        src,
        roxmltree::ParsingOptions {
            nodes_limit: 10000,
            ..Default::default()
        },
    )?;
    let root = xml.root_element();
    let num = |s: &str| {
        s.parse::<f64>()
            .ok()
            .filter(|n| n.is_finite() && n.abs() <= 100_000.)
            .ok_or("invalid SVG coordinate")
    };
    let dimension = |s| {
        num(root.attribute(s).ok_or("missing SVG dimensions")?).and_then(|n| {
            if n > 0. && n <= 16384. {
                Ok(n)
            } else {
                Err("invalid SVG size")
            }
        })
    };
    let (w, h) = (dimension("width")?, dimension("height")?);
    if !root.has_tag_name("svg") {
        return Err("expected SVG root".into());
    }
    let mut out = String::new();
    let mut cursor = 0;
    let mut glyphs = 0;
    let face = Face::parse(notum_fonts::regular_face(), 0)?;
    for n in xml.descendants().filter(|n| n.is_element()) {
        let tag = n.tag_name().name();
        if n.tag_name().namespace() != Some("http://www.w3.org/2000/svg")
            || n.ancestors().count() > 32
            || (n != root
                && !matches!(
                    tag,
                    "g" | "path"
                        | "rect"
                        | "circle"
                        | "ellipse"
                        | "line"
                        | "polyline"
                        | "polygon"
                        | "text"
                        | "title"
                        | "desc"
                ))
        {
            return Err(format!("unsupported SVG element {tag}").into());
        }
        if !matches!(tag, "svg" | "g") && n.children().any(|child| child.is_element()) {
            return Err("invalid SVG nesting".into());
        }
        for a in n.attributes() {
            let v = a.value();
            if a.namespace().is_some() {
                return Err("unsupported SVG attribute namespace".into());
            }
            match a.name() {
                "x" | "y" | "x1" | "x2" | "y1" | "y2" | "width" | "height" | "cx" | "cy" | "r"
                | "rx" | "ry" | "stroke-width" | "font-size" | "opacity" => {
                    num(v)?;
                }
                "fill" | "stroke"
                    if v == "none"
                        || matches!(v, "black" | "white")
                        || v.strip_prefix('#').is_some_and(|hex| {
                            matches!(hex.len(), 3 | 6) && hex.bytes().all(|c| c.is_ascii_hexdigit())
                        }) => {}
                "d" | "points"
                    if v.bytes()
                        .all(|b| b"MmLlHhVvCcSsQqTtAaZzEe0123456789.,-+ \r\t\n".contains(&b)) => {}
                "viewBox" if n == root => {
                    let nums = v
                        .split_whitespace()
                        .map(num)
                        .collect::<std::result::Result<Vec<_>, _>>()?;
                    if nums != [0., 0., w, h] {
                        return Err("SVG viewBox must match width and height".into());
                    }
                }
                _ => return Err(format!("unsupported SVG attribute {}", a.name()).into()),
            }
        }
        if tag == "text" {
            let text = n.text().unwrap_or("");
            glyphs += text.chars().count();
            if glyphs > 2048 {
                return Err("too many SVG label characters".into());
            }
            let mut x = num(n.attribute("x").unwrap_or("0"))?;
            let y = num(n.attribute("y").unwrap_or("0"))?;
            let scale =
                num(n.attribute("font-size").unwrap_or("16"))? / f64::from(face.units_per_em());
            let fill = n.attribute("fill").unwrap_or("black");
            out.push_str(&src[cursor..n.range().start]);
            let label = text
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;");
            write!(out, r#"<g fill="{fill}" aria-label="{label}">"#)?;
            for c in text.chars() {
                let glyph = face.glyph_index(c).ok_or("unknown SVG label glyph")?;
                let mut path = notum_fonts::Outline::default();
                if face.outline_glyph(glyph, &mut path).is_some() {
                    write!(
                        out,
                        r#"<path transform="translate({x} {y}) scale({scale} -{scale})" d="{}"/>"#,
                        path.0
                    )?;
                }
                x += scale * f64::from(face.glyph_hor_advance(glyph).unwrap_or(0));
            }
            out.push_str("</g>");
            cursor = n.range().end;
        }
    }
    out.push_str(&src[cursor..]);
    Ok((w, h, out))
}

/// Apply the same project boundary as figures to external chart data.
pub fn csv(dir: &Path, name: &str) -> Result<Vec<u8>> {
    if !name.ends_with(".csv") {
        return Err("expected .csv data".into());
    }
    project(dir, name, 1 << 20)
}

/// Manuscript fragments share the root project's asset boundary.
pub fn fragment(dir: &Path, name: &str) -> Result<String> {
    if !name.ends_with(".notum") {
        return Err("expected a project-relative .notum include".into());
    }
    Ok(String::from_utf8(project(dir, name, MAX_SOURCE)?).map_err(|_| "include must be UTF-8")?)
}

/// Read a selected LaTeX template dependency as data. TeX syntax is opaque here.
/// Extension, nesting and aggregate limits are enforced by the project builder.
pub fn latex_file(dir: &Path, name: &str, remaining: &mut usize) -> Result<Vec<u8>> {
    let bytes = project(dir, name, MAX_SOURCE.min(*remaining))?;
    *remaining -= bytes.len();
    Ok(bytes)
}
