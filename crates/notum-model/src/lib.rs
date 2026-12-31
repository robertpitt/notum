//! Revision-local source nodes. All byte ranges are half open in the original
//! UTF-8 manuscript, before whitespace folding or numbering. Keep that revision
//! for editing. Authored labels are the stable targets across revisions.
#![forbid(unsafe_code)]
pub use notum_math_expand::Authored as MathSource;
use serde::Deserialize;
use std::ops::Range;

/// Font size inherited by a text block before theme or local size overrides.
/// The parser uses this for em lengths and layout for unstyled text.
pub fn text_size_pt(kind: &str, book_theme: bool) -> f64 {
    match (kind, book_theme) {
        ("title" | "chapter" | "appendix" | "index", true) => 17.28,
        ("title", false) => 22.,
        ("chapter" | "appendix" | "index", false) => 17.,
        ("section" | "bibliography", true) => 14.4,
        ("section" | "bibliography", false) | ("byline" | "subsection", true) => 12.,
        ("byline" | "subsection", false) | ("equation", _) => 11.,
        ("abstract" | "entry", true) | ("caption" | "code", _) => 9.,
        ("entry", false) => 8.6,
        ("table-head" | "cell", _) => 8.5,
        ("margin" | "note" | "footnote", _) => 8.,
        _ => 10.,
    }
}

/// Unique within a parse. Zero is reserved for legacy deserialized blocks.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub usize);

/// A formatted run or semantic insertion. Use the span to recover its spelling.
#[derive(Debug)]
pub struct Inline {
    pub id: NodeId,
    pub span: Range<usize>,
    /// Outer emphasis on a compound run. Simple styled words retain their
    /// original Strong and Emphasis variants and delimiter-inclusive spans.
    pub format: InlineFormat,
    pub kind: InlineKind,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InlineFormat {
    pub bold: bool,
    pub italic: bool,
}

/// Citation and Math indices are local to the containing block. Display
/// equations carry a numbered block and can be targeted by a Reference.
#[derive(Debug)]
pub enum InlineKind {
    Text(String),
    Strong(String),
    Emphasis(String),
    /// The stable target key and its resolved identity in this revision.
    Reference {
        target: String,
        label: String,
        target_node: NodeId,
        /// Keep explicit text even when it happens to equal the original counter.
        custom: bool,
    },
    Literal(String),
    /// Authored link text and validated absolute HTTPS destination.
    External {
        url: String,
        label: String,
    },
    /// Numbered insertion. The matching footnote block follows this paragraph.
    Footnote(usize),
    Citation(usize),
    Math(usize),
}

/// The span selects just the key, without @, commas or whitespace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CitationKey {
    pub key: String,
    pub span: Range<usize>,
    pub line: usize,
    pub column: usize,
}

/// Cell content is independent of general prose links, labels and citations.
#[derive(Debug)]
pub enum CellRun {
    Text(String),
    Emphasis(String),
    Strong(String),
    /// Compiler-generated inline MathML.
    Math(notum_math_syntax::Tree),
}

#[derive(Debug)]
pub struct TableCell {
    pub column: usize,
    pub columns: usize,
    pub rows: usize,
    pub runs: Vec<CellRun>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ColumnWidth {
    Auto,
    /// A fraction of the measure left after fixed and percentage columns.
    Share {
        percent: f64,
        subtract_pt: f64,
    },
    Points(f64),
    Percent(f64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableRules {
    None,
    Header,
    Rows,
    Grid,
}

impl TableCell {
    /// A single number, including integers. Mixed content and exponents
    /// fall back to right alignment to avoid ambiguous decimal anchors.
    pub fn decimal<'a>(&self, label: &'a str) -> Option<(&'a str, &'a str)> {
        if self.columns != 1
            || self.runs.len() > 1
            || matches!(self.runs.first(), Some(CellRun::Math(_)))
        {
            return None;
        }
        let (whole, frac) = label.split_once('.').unwrap_or((label, ""));
        let digits = whole.strip_prefix(['+', '-', '−']).unwrap_or(whole);
        if digits.is_empty()
            || !digits
                .bytes()
                .chain(frac.bytes())
                .all(|b| b.is_ascii_digit())
        {
            return None;
        }
        Some(label.split_at(whole.len()))
    }
}

/// Row zero holds column headings. Each label has one corresponding cell.
/// Spanned positions have no duplicate label or cell.
#[derive(Debug)]
pub struct Table {
    pub rows: Vec<Vec<String>>,
    pub cells: Vec<Vec<TableCell>>,
    pub caption: String,
    pub align: Vec<String>,
    pub widths: Vec<ColumnWidth>,
    pub padding_pt: Option<f64>,
    pub rules: TableRules,
    pub stripe: bool,
    pub shaded_header: bool,
    pub header_fill: Option<Rgb>,
    pub header_color: Option<Rgb>,
    pub header_face: Option<TextFace>,
    pub cell_face: Option<TextFace>,
    pub cell_color: Option<Rgb>,
}

/// A lowered article with original UTF-8 byte ranges. Ranges exclude surrounding
/// whitespace. `spans[i]` covers `paper.blocks[i]`, including any command name,
/// arguments and delimiters. Configuration commands do not emit blocks.
#[derive(Debug)]
pub struct ParsedPaper {
    pub paper: Paper,
    pub spans: Vec<Range<usize>>,
}

#[derive(Deserialize, Debug)]
pub struct Cite {
    #[serde(skip)]
    pub occurrence: NodeId,
    #[serde(skip)]
    pub targets: Vec<CitationKey>,
    pub keys: Vec<String>,
    pub page: Option<String>,
}

/// A separate block per item allows numbering, citations and source spans
/// to survive column and page breaks. Group and index both start at one.
#[derive(Debug, PartialEq)]
pub struct ListItem {
    pub group: usize,
    /// One-based position among siblings.
    pub index: usize,
    /// First ordinal at this level (one for a bullet list).
    pub start: usize,
    /// Zero for an outer list item, up to seven for nested items.
    pub depth: u8,
    pub ordered: bool,
}

/// Opaque sRGB triplet. Formatting always emits a safe CSS hex colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb(pub [u8; 3]);

impl Rgb {
    /// Parse a Notum palette name or a quoted six-digit RGB literal.
    pub fn parse(raw: &str) -> Option<Self> {
        if let Some(hex) = raw.strip_prefix("\"#").and_then(|s| s.strip_suffix('"')) {
            if hex.len() != 6 || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
                return None;
            }
            let [_, r, g, b] = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
            return Some(Self([r, g, b]));
        }
        let rgb = match raw.strip_prefix("light-").unwrap_or(raw) {
            "black" => [0; 3],
            "white" => [255; 3],
            "ink" => [30, 51, 63],
            "teal" => [0, 110, 107],
            "blue" => [44, 95, 163],
            "orange" => [207, 85, 41],
            "gold" => [183, 124, 25],
            "purple" => [119, 75, 145],
            "red" => [180, 48, 69],
            "gray" => [117, 133, 140],
            _ => return None,
        };
        Some(Self(if raw.starts_with("light-") {
            rgb.map(|v| 222 + v / 8)
        } else {
            rgb
        }))
    }
}

impl std::fmt::Display for Rgb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [r, g, b] = self.0;
        write!(f, "#{r:02x}{g:02x}{b:02x}")
    }
}

/// Running text is inherited across page boundaries until changed or reset.
#[derive(Debug, Default)]
pub enum RunningText {
    #[default]
    Inherit,
    Off,
    Text(String),
}

impl RunningText {
    pub fn resolve<'a>(&'a self, previous: Option<&'a str>) -> Option<&'a str> {
        match self {
            Self::Inherit => previous,
            Self::Off => None,
            Self::Text(text) => Some(text),
        }
    }
}

/// Resolved physical sheet and margins in millimetres, before a bleed spread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageGeometry {
    pub width_mm: f64,
    pub height_mm: f64,
    pub margin_x_mm: f64,
    pub margin_y_mm: f64,
}

/// Optional overrides on a page boundary, stored separately from ordinary prose.
#[derive(Debug, Default)]
pub struct PageChange {
    /// Remains in effect until another sheet change, including across automatic breaks.
    pub geometry: Option<PageGeometry>,
    pub running: [RunningText; 6],
    /// Fractions of usable width after gaps, in reading order.
    pub widths: Option<[f64; 6]>,
    pub gap_mm: Option<f64>,
    pub balance: Option<bool>,
    pub header: RunningText,
    pub footer: RunningText,
}

/// Placement policy for illustrations and tables.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Float {
    #[default]
    Auto,
    Here,
    Top,
    Next,
}

/// Page artwork. Left and right select halves of the same two-page crop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bleed {
    Page,
    Spread,
    Left,
    Right,
}

/// Authored contact information for one byline. The name remains rich inline text.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Author {
    pub affiliation: Option<String>,
    pub department: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    pub email: Option<String>,
    pub orcid: Option<String>,
    pub corresponding: bool,
}

/// Optional submission fields on the manuscript title, independent of its layout.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Publication {
    pub short_title: Option<String>,
    pub keywords: Option<String>,
    pub conference: Option<String>,
    pub date: Option<String>,
    pub location: Option<String>,
    pub doi: Option<String>,
    pub isbn: Option<String>,
}

/// The scope of a statement's counter, independent of its printed label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatementNumbering {
    Document,
    Section,
    Division,
    Off,
}

/// The authored statement heading. Renderers can keep a live counter without
/// parsing generated prose or mistaking a numeric tag for an automatic number.
#[derive(Debug, PartialEq, Eq)]
pub struct Statement {
    pub name: String,
    pub title: Option<String>,
    pub tag: Option<String>,
    pub counter: String,
    pub numbering: StatementNumbering,
}

#[derive(Deserialize, Debug, Default)]
pub struct Block {
    #[serde(skip)]
    pub statement: Option<Box<Statement>>,
    #[serde(skip)]
    pub author: Option<Box<Author>>,
    #[serde(skip)]
    pub bleed: Option<Bleed>,
    /// The marker for this note is in its owner’s inline runs.
    #[serde(skip)]
    pub inline_note: bool,
    #[serde(skip)]
    pub float: Float,
    #[serde(skip)]
    pub container: Option<Container>,
    #[serde(skip)]
    pub item: Option<ListItem>,
    /// Printed contents entry. Divisions are level zero, section levels are 1–3.
    #[serde(skip)]
    pub outline_level: Option<u8>,
    /// Column count from this explicit page boundary onward.
    #[serde(skip)]
    pub new_columns: Option<u8>,
    #[serde(skip)]
    pub page_change: Option<Box<PageChange>>,
    #[serde(skip)]
    pub keep_next: bool,
    #[serde(skip)]
    pub widows: Option<u8>,
    #[serde(skip)]
    pub orphans: Option<u8>,
    #[serde(skip)]
    pub space_before_pt: Option<f64>,
    #[serde(skip)]
    pub tag_size_pt: Option<f64>,
    #[serde(skip)]
    pub inset_pt: Option<f64>,
    #[serde(skip)]
    pub text_align: Option<TextAlign>,
    #[serde(skip)]
    pub size_pt: Option<f64>,
    /// Explicit baseline distance, in points.
    #[serde(skip)]
    pub leading_pt: Option<f64>,
    #[serde(skip)]
    pub color: Option<Rgb>,
    #[serde(skip)]
    pub space_after_pt: Option<f64>,
    #[serde(skip)]
    pub face: Option<TextFace>,
    /// Optional language override for one paragraph.
    #[serde(skip)]
    pub language: Option<String>,
    #[serde(skip)]
    pub node: NodeId,
    #[serde(skip)]
    pub span: Range<usize>,
    #[serde(skip)]
    pub authored_label: Option<String>,
    #[serde(skip)]
    pub inlines: Vec<Inline>,
    #[serde(skip)]
    pub math: Vec<notum_math_syntax::Tree>,
    #[serde(skip)]
    pub display_tree: Option<notum_math_syntax::Tree>,
    /// Optional authored notation by expression root ID, including table cells.
    /// The expanded trees remain authoritative for semantics and rendering.
    #[serde(skip)]
    pub math_sources: std::collections::BTreeMap<String, MathSource>,
    /// Presentation of a code block. Plain blocks keep None.
    #[serde(skip)]
    pub code: Option<CodeStyle>,
    #[serde(skip)]
    pub table: Option<Table>,
    #[serde(skip)]
    pub alt: Option<String>,
    #[serde(skip)]
    pub span_all: bool,
    /// A display with no explicit span can widen if it cannot fit one column.
    #[serde(skip)]
    pub auto_span: bool,
    /// Generated caption or section number preceding the authored inline runs.
    #[serde(skip)]
    pub prefix: String,
    pub kind: String,
    pub id: String,
    pub line: Option<usize>,
    /// Plain prose with source citations and maths, or display MathML.
    /// Only the legacy parse() adapter inserts compatibility markers.
    /// New semantic consumers should use inlines and their linked data.
    pub text: String,
    #[serde(default)]
    pub cites: Vec<Cite>,
    #[serde(default)]
    pub note: String,
    #[serde(skip)]
    pub graph: Option<Graph>,
    #[serde(skip)]
    pub artwork: Option<Artwork>,
    #[serde(skip)]
    pub chart: Option<Chart>,
    #[serde(skip)]
    pub data_span: Option<std::ops::Range<usize>>,
    #[serde(skip)]
    pub image: Option<(String, f64)>,
    /// Horizontal share of unused space before a figure (0, 0.5 or 1).
    #[serde(skip)]
    pub graphic_align: Option<f64>,
    /// Preserve the aspect ratio of imported images, networks and drawings.
    #[serde(skip)]
    pub max_height_pt: Option<f64>,
}

/// Optional furniture and colour for literal source. The text itself stays in
/// `Block::text`, so numbers and colours never enter the logical document.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CodeStyle {
    pub frame: bool,
    pub numbers: bool,
    /// Set only for a language with highlighting rules.
    pub highlight: bool,
    pub monospace: bool,
    pub fill: Option<Rgb>,
    pub border: Option<Rgb>,
}

impl CodeStyle {
    pub const FILL: Rgb = Rgb([246, 248, 252]);
    pub const BORDER: Rgb = Rgb([110, 124, 148]);
}

#[derive(Debug)]
pub enum Sources {
    File(String),
    Inline(String),
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

/// A selectable member of the article's text family.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TextFace {
    #[default]
    Regular,
    Bold,
    Italic,
}

/// A lexical column scope in logical block order. No generated content
/// is needed to switch geometry and no page break is implied.
#[derive(Debug)]
pub struct ColumnRegion {
    pub blocks: Range<usize>,
    pub columns: u8,
    pub widths: Option<[f64; 6]>,
    pub gap_mm: f64,
    pub balance: bool,
}

#[derive(Debug)]
pub struct Paper {
    pub publication: Publication,
    pub font: String,
    pub math_font: String,
    /// Document-wide paper colour, beneath running text and full-bleed artwork.
    pub background: Option<Rgb>,
    pub link_color: Option<Rgb>,
    pub margin_y_mm: Option<f64>,
    pub running: [RunningText; 6],
    pub running_size: Option<f64>,
    pub running_face: Option<TextFace>,
    pub running_gap: Option<f64>,
    pub column_regions: Vec<ColumnRegion>,
    /// Physical page extent before subtracting margins.
    pub width_mm: f64,
    pub height_mm: f64,
    /// Repeated left margin text and right-edge A-Z locator.
    pub side_note: Option<String>,
    pub tab: Option<char>,
    pub grid_pt: Option<f64>,
    pub dropcap: Option<u8>,
    pub hyphenate: bool,
    pub template: String,
    pub running_head: Option<String>,
    pub running_foot: Option<String>,
    pub balance: bool,
    /// Derive the first and last headword on each page after pagination.
    pub headwords: bool,
    /// Let selected punctuation project slightly into the margins.
    pub optical: bool,
    pub face: TextFace,
    pub byline_face: TextFace,
    /// OpenType settings in tag=value form, such as liga=0.
    pub features: Vec<String>,
    pub language: Option<String>,
    pub margin_mm: f64,
    pub gap_mm: f64,
    pub columns: u8,
    /// Fractions for the initial flow. None selects equal, balanceable columns.
    pub widths: Option<[f64; 6]>,
    pub sources: Option<Sources>,
    pub style: String,
    pub blocks: Vec<Block>,
    pub full_width_references: bool,
}

impl Paper {
    /// Book typography uses a centred opening and indented prose.
    pub fn is_book(&self) -> bool {
        self.template == "book"
    }

    /// The opening sheet. Later changes are stored on page break blocks.
    pub fn opening_geometry(&self) -> PageGeometry {
        PageGeometry {
            width_mm: self.width_mm,
            height_mm: self.height_mm,
            margin_x_mm: self.margin_mm,
            margin_y_mm: self.margin_y_mm.unwrap_or(self.margin_mm),
        }
    }
}

/// A deliberately narrow absolute HTTPS subset for URI actions in every
/// output. ASCII DNS or IPv4 host, optional port and visible URI characters.
/// Percent encoding is confined to the path, query and fragment.
pub fn valid_https(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    if url.len() > 2048 {
        return false;
    }
    let at = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, suffix) = rest.split_at(at);
    let host = if let Some((host, port)) = authority.split_once(':') {
        if !port.bytes().all(|b| b.is_ascii_digit()) || !matches!(port.parse::<u16>(), Ok(1..)) {
            return false;
        }
        host
    } else {
        authority
    };
    if host.len() > 253
        || !host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return false;
    }
    // Browsers interpret numeric final labels as IPv4. Restrict these
    // to canonical dotted addresses and exclude shorthand and hex forms.
    let last = host.rsplit('.').next().unwrap_or_default();
    let hex = last.strip_prefix("0x").or_else(|| last.strip_prefix("0X"));
    if (last.bytes().all(|b| b.is_ascii_digit())
        || hex.is_some_and(|n| n.bytes().all(|b| b.is_ascii_hexdigit())))
        && host.parse::<std::net::Ipv4Addr>().is_err()
    {
        return false;
    }
    let mut bytes = suffix.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            for _ in 0..2 {
                if !bytes.next().is_some_and(|c| c.is_ascii_hexdigit()) {
                    return false;
                }
            }
        } else if !b.is_ascii_alphanumeric() && !b"-._~:/?#@!$&'()*+,;=".contains(&b) {
            return false;
        }
    }
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Dataset {
    Inline(std::sync::Arc<str>),
    Csv(String),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Bar,
    Line,
    Scatter,
    Area,
    Step,
    Lollipop,
    Stacked,
}
#[derive(Debug)]
pub struct Series {
    pub field: String,
    pub mark: Mark,
    pub color: [u8; 3],
}
#[derive(Debug)]
pub struct Chart {
    pub data: Dataset,
    pub x: String,
    pub series: Vec<Series>,
    pub reference: Option<(f64, String)>,
    pub grid: bool,
    pub legend: bool,
    pub width: f64,
    pub height_mm: f64,
    pub numeric_x: bool,
}

impl Chart {
    pub fn is_inline(&self) -> bool {
        matches!(self.data, Dataset::Inline(_))
    }
}

/// Diagram relationships use stable declaration-order node and group indices.
/// Authored dimensions and manual positions are in points, width is a fraction.
#[derive(Debug, Clone)]
pub struct Graph {
    pub style: GraphStyle,
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    pub groups: Vec<GraphGroup>,
    pub layout: String,
    pub direction: String,
    pub routing: String,
    pub spacing: f64,
    pub width: f64,
    /// Zero requests automatic grid dimensions.
    pub columns: usize,
    /// Dataset and source/target column names. External files resolve at render time.
    pub data: Option<(Dataset, String, String)>,
}

#[derive(Debug, Clone)]
pub struct GraphStyle {
    /// Inner separation in points. None selects the original shape-specific padding.
    pub node_padding_pt: Option<f64>,
    pub node_shape: String,
    pub node_color: String,
    pub node_fill: Option<Rgb>,
    pub node_stroke: f64,
    pub edge_color: Rgb,
    pub edge_stroke: f64,
}

impl GraphStyle {
    /// Apply the same defaults to declared, inferred and data-backed nodes.
    pub fn node(&self, id: String, label: String, group: Option<usize>) -> GraphNode {
        GraphNode {
            id,
            label,
            group,
            position: None,
            shape: self.node_shape.clone(),
            color: self.node_color.clone(),
            fill: self.node_fill,
            stroke: self.node_stroke,
        }
    }
}

#[derive(Debug, Clone)]
pub struct GraphNode {
    pub stroke: f64,
    pub fill: Option<Rgb>,
    pub id: String,
    pub label: String,
    pub shape: String,
    pub color: String,
    pub group: Option<usize>,
    pub position: Option<(f64, f64)>,
}

#[derive(Debug, Clone)]
pub struct GraphEdge {
    pub from: usize,
    pub to: usize,
    pub label: String,
    pub directed: bool,
}

#[derive(Debug, Clone)]
pub struct GraphGroup {
    pub label: String,
    pub parent: Option<usize>,
}

impl Graph {
    pub fn is_inline(&self) -> bool {
        !matches!(self.data, Some((Dataset::Csv(_), _, _)))
    }
}

/// An authored drawing, or a function plot when axes are supplied.
/// The width is relative to the enclosing column or full-width span.
#[derive(Debug)]
pub struct Artwork {
    pub high_detail: bool,
    pub book_theme: bool,
    pub width: f64,
    pub axes: Option<PlotAxes>,
    pub body: String,
}

#[derive(Debug)]
pub struct PlotAxes {
    pub domain: String,
    pub range: String,
    pub grid: bool,
    pub height_pt: f64,
}

/// A horizontal row is an indivisible pagination unit. Indices address
/// blocks in document order and widths split the space left after gaps.
#[derive(Clone, Debug)]
pub struct Container {
    pub first: usize,
    pub end: usize,
    /// None denotes a shared panel caption below the boxes.
    pub column: Option<usize>,
    pub widths: std::sync::Arc<[f64]>,
    /// Tracks occupied by each box. Spanning boxes absorb interior gutters.
    /// Entries beyond widths.len() are unused and zero.
    pub tracks: [u8; 8],
    pub gap_mm: f64,
    pub span: bool,
    pub panel: bool,
}
