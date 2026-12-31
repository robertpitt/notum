//! Static vocabulary for the Notum grammar. Names exclude the leading `@`.
//! Values and defaults use source spelling, including quotes and units.

#![forbid(unsafe_code)]

/// Built-in document themes in release order, with the implicit theme first.
pub const THEMES: &[&str] = &["article", "report", "book", "letter", "slides"];

mod catalog;
mod paper;
mod structured;
mod values;
mod visual;
pub use paper::{DEFAULT_PAPER, PaperSize, paper_size};
use std::sync::OnceLock;
pub use values::{is_drawing_name, plot_interval, stroke_points};
pub use visual::{PALETTE, THEME_ROLES, is_visual_property, theme_role, visual_field};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Context {
    Document,
    Body,
    Inline,
    Row,
    Panel,
    Grid,
    Box,
    Chart,
    Graph,
    Group,
    Draw,
    Plot,
    Math,
    Table,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BodyKind {
    None,
    Inline,
    Blocks,
    Literal,
    Math,
    Table,
    Data,
    Chart,
    Graph,
    Draw,
    Plot,
    Bibliography,
    Row,
    Panel,
    Grid,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ValueType {
    Enum(&'static [&'static str]),
    /// Inclusive bounds.
    Integer(usize, usize),
    Number,
    Millimetres(u16, u16),
    Points(u16, u16),
    /// Absolute length with inclusive bounds expressed in points.
    Length(u16, u16),
    Coordinate,
    Thickness,
    Percentage,
    String,
    StringOrOff,
    TrackWidths,
    BoxWidth,
    TableWidths,
    AlignmentList,
    RegionList,
    FeatureMap,
    HexColor,
    Color,
    Ink,
    StyleList,
    Opacity,
    Stroke,
    LanguageTag,
    Identifier,
    AssetPath,
    Label,
    Reference,
    Dataset,
    DatasetColumn,
    Node,
    Point,
    Expression,
    Interval,
    MathLabel,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ArgumentSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub kind: ValueType,
    pub required: bool,
    /// Zero-based index. Named options have no position.
    pub position: Option<usize>,
    pub default: Option<&'static str>,
    pub variadic: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CommandSpec {
    pub name: &'static str,
    pub description: &'static str,
    /// Editor snippet including the leading `@` and numbered tab stops.
    pub snippet: &'static str,
    pub arguments: &'static [ArgumentSpec],
    pub body: BodyKind,
}

impl CommandSpec {
    pub fn option(&self, name: &str) -> Option<&'static ArgumentSpec> {
        let key = if self.name == "list" && name == "type" {
            "kind"
        } else {
            name
        };
        self.arguments.iter().find(|a| !a.variadic && a.name == key)
    }

    pub fn positional(&self, index: usize) -> Option<&'static ArgumentSpec> {
        self.arguments.iter().find(|a| {
            a.position
                .is_some_and(|i| index == i || (index > i && a.variadic))
        })
    }

    /// Conditional forms are handled separately by the parser.
    pub fn requires_body(&self) -> bool {
        self.body != BodyKind::None
            && !matches!(
                self.name,
                "data" | "sources" | "table" | "math" | "node" | "chart" | "figure" | "theme"
            )
    }
}

/// The block vocabulary, including the contextual wrappers `box` and `subfigure`.
pub fn command(name: &str) -> Option<&'static CommandSpec> {
    lookup(Context::Document, name).or_else(|| catalog::PANEL.iter().find(|c| c.name == name))
}

/// Find an exact command in this context. Build the index from the ordered
/// vocabulary once, so repeated lookups during expansion skip scope filtering.
pub fn lookup(context: Context, name: &str) -> Option<&'static CommandSpec> {
    type ByInitial = [Vec<&'static CommandSpec>; 26];
    static INDEX: [OnceLock<ByInitial>; Context::Table as usize + 1] =
        [const { OnceLock::new() }; _];

    let initial = *name.as_bytes().first()?;
    if !initial.is_ascii_lowercase() {
        return None;
    }
    let Some(index) = INDEX.get(context as usize) else {
        // A new context appended after Table still has a working vocabulary.
        return commands(context).find(|spec| spec.name == name);
    };
    let buckets = index.get_or_init(|| {
        let mut buckets = ByInitial::default();
        for spec in commands(context) {
            buckets[usize::from(spec.name.as_bytes()[0] - b'a')].push(spec);
        }
        buckets
    });
    buckets[usize::from(initial - b'a')]
        .iter()
        .copied()
        .find(|spec| spec.name == name)
}

/// Enumerate valid commands in source order. Ordering and cross-argument
/// constraints, such as placing a footnote after prose, belong to lowering.
pub fn commands(context: Context) -> impl Iterator<Item = &'static CommandSpec> {
    use Context::*;
    use catalog::*;
    let local = match context {
        Document | Body | Box => BLOCKS,
        Panel => PANEL,
        Grid => GRID_ITEMS,
        Inline => INLINE,
        Row => ROW,
        Chart => CHART,
        Graph | Group => GRAPH,
        Plot => PLOT,
        Draw => DRAW,
        Math => MATH,
        Table => TABLE,
    };
    let graphics = if matches!(context, Panel | Grid) {
        BLOCKS
    } else {
        &[]
    };
    let scoped = matches!(context, Draw | Plot | Graph | Group | Chart)
        .then(|| BLOCKS.iter().find(|cmd| cmd.name == "with").unwrap());
    local
        .iter()
        .chain(scoped)
        .chain(graphics)
        .filter(move |cmd| match context {
            Body => !matches!(
                cmd.name,
                "page" | "theme" | "sources" | "title" | "author" | "abstract" | "columns"
            ),
            Box => matches!(
                cmd.name,
                "paragraph"
                    | "with"
                    | "math"
                    | "list"
                    | "code"
                    | "figure"
                    | "draw"
                    | "plot"
                    | "chart"
                    | "graph"
                    | "equation"
                    | "table"
            ),
            Grid => matches!(cmd.name, "region" | "cell" | "for" | "if" | "else" | "let"),
            Panel => matches!(
                cmd.name,
                "box" | "subfigure" | "figure" | "draw" | "plot" | "chart" | "graph"
            ),
            Group => cmd.name != "edge",
            _ => true,
        })
}

/// The expression vocabulary accepted by `notum-plots`. Variables depend on
/// the command (x for functions and t for parametric or polar curves).
pub const PLOT_FUNCTIONS: &[&str] = &[
    "sin", "cos", "tan", "asin", "acos", "atan", "sinh", "cosh", "tanh", "exp", "ln", "log10",
    "sqrt", "abs", "floor", "ceil", "round", "sign",
];
pub const PLOT_CONSTANTS: &[&str] = &["pi", "e"];

/// Find a likely typo in a set of language keywords. The restricted
/// Damerau–Levenshtein distance counts a neighbouring swap as one edit.
/// Short names allow one mistake and longer names allow two. Break ties
/// lexicographically, independent of registry or hash iteration order.
///
/// Only ASCII keywords up to 64 bytes participate. Work is bounded per
/// candidate, with three fixed rows on the stack and no heap allocations.
pub fn closest<'a>(word: &str, candidates: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    if word.is_empty() || word.len() > 64 || !word.is_ascii() {
        return None;
    }
    let word = word.as_bytes();
    let limit = if word.len() < 5 { 1 } else { 2 };
    let mut best = None;
    for candidate in candidates {
        if candidate.is_empty()
            || candidate.len() > 64
            || !candidate.is_ascii()
            || candidate.len().abs_diff(word.len()) > limit
        {
            continue;
        }
        let mut prev2 = [0u8; 65];
        let mut prev = std::array::from_fn::<_, 65, _>(|i| i as u8);
        let mut curr = [0u8; 65];
        let other = candidate.as_bytes();
        for (i, &b) in other.iter().enumerate() {
            curr[0] = (i + 1) as u8;
            for (j, &a) in word.iter().enumerate() {
                let mut edits = (curr[j] + 1)
                    .min(prev[j + 1] + 1)
                    .min(prev[j] + u8::from(a != b));
                if i > 0 && j > 0 && word[j - 1] == b && other[i - 1] == a {
                    edits = edits.min(prev2[j - 1] + 1);
                }
                curr[j + 1] = edits;
            }
            std::mem::swap(&mut prev2, &mut prev);
            std::mem::swap(&mut prev, &mut curr);
        }
        let score = prev[word.len()] as usize;
        if score <= limit && best.is_none_or(|pair| (score, candidate) < pair) {
            best = Some((score, candidate));
        }
    }
    best.map(|(_, candidate)| candidate)
}
