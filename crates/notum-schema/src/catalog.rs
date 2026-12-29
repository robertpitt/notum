use super::{
    ArgumentSpec as Arg, BodyKind, CommandSpec as Cmd,
    ValueType::{self, *},
};

const fn arg(name: &'static str, kind: ValueType, description: &'static str) -> Arg {
    Arg {
        name,
        kind,
        description,
        required: false,
        position: None,
        default: None,
        variadic: false,
    }
}

impl Arg {
    const fn required(self) -> Self {
        Self {
            required: true,
            ..self
        }
    }
    const fn pos(self, index: usize) -> Self {
        Self {
            position: Some(index),
            ..self
        }
    }
    const fn default(self, value: &'static str) -> Self {
        Self {
            default: Some(value),
            ..self
        }
    }
    const fn variadic(self) -> Self {
        Self {
            variadic: true,
            ..self
        }
    }
}

macro_rules! cmd {
    ($name:literal,$body:ident,$description:literal,$snippet:literal,$($arg:expr),* $(,)?) => {
        Cmd {name:$name,body:BodyKind::$body,description:$description,
            snippet:concat!("@",$name,$snippet),arguments:&[$($arg),*]}
    };
}

const SWITCH: ValueType = Enum(&["true", "false", "on", "off"]);
const FACE: ValueType = Enum(&["regular", "italic", "bold"]);
const COLUMNS: ValueType = Enum(&["1", "2", "3", "4", "5", "6"]);
const MM: ValueType = Millimetres(0, u16::MAX);
const ID: Arg = arg("id", Label, "Stable label for @ref");
const WIDTH: Arg = arg("width", Percentage, "Fraction of the available width");
const SPAN: Arg = arg(
    "span",
    Enum(&["column", "all"]),
    "Span one column or the entire text area",
)
.default("column");
const BOX_WIDTH: Arg = arg(
    "width",
    BoxWidth,
    "Percentage, fractional share, auto or fill",
);
const ALIGN: Arg = arg(
    "align",
    Enum(&["left", "center", "right"]),
    "Placement within the available width",
)
.default("center");
const HEIGHT: Arg = arg("height", Length(1, 2000), "Maximum graphic height");
const ALT: Arg = arg("alt", String, "Text alternative for the figure");
const CAPTION: Arg = arg("caption", String, "Caption below the graphic");
const GAP: Arg = arg("gap", MM, "Space between boxes").default("4mm");
const DATA: Arg = arg("data", Dataset, "Name of a preceding @data declaration");
const GRID: Arg = arg("grid", SWITCH, "Show grid lines").default("on");

const MASTER: Arg = arg("master", Identifier, "Name of a declared page master");
const DECLARATION_NAME: Arg = arg("name", Identifier, "Name of the new rule")
    .pos(0)
    .required();
const EXTENDS: Arg = arg(
    "extends",
    Identifier,
    "Inherit from an earlier compatible rule",
);
const PAPER: Arg = arg(
    "paper",
    Enum(super::paper::CHOICES),
    "Paper size or custom dimensions",
)
.pos(0);
const ORIENTATION: Arg = arg(
    "orientation",
    Enum(&["portrait", "landscape"]),
    "Set the long edge vertically or horizontally",
);
const PAPER_WIDTH: Arg = arg(
    "width",
    Millimetres(25, 500),
    "Required for custom paper only",
);
const PAPER_HEIGHT: Arg = arg(
    "height",
    Millimetres(25, 500),
    "Required for custom paper only",
);
const MARGIN: Arg = arg(
    "margin",
    MM,
    "Uniform page margin. The default depends on paper and theme",
);
const MARGIN_X: Arg = arg("margin_x", MM, "Left and right margins");
const MARGIN_Y: Arg = arg("margin_y", MM, "Top and bottom margins");
const WIDTHS: Arg = arg(
    "widths",
    TrackWidths,
    "Track sizes such as [1fr, 2fr] or [40%, 60%]",
);
const FLOAT: Arg = arg(
    "float",
    Enum(&["here", "next", "top"]),
    "Placement in the flow",
);
const NAMED_STYLE: Arg = arg("style", StyleList, "Named style or ordered list of styles");
const SIZE: Arg = arg("size", Points(6, 64), "Text size");
const TEXT_ALIGN: Arg = arg(
    "text_align",
    Enum(&["left", "center", "right"]),
    "Horizontal text alignment",
);
const LEADING: Arg = arg("leading", Points(6, 72), "Baseline distance");
const TEXT_COLOR: Arg = arg("color", Color, "Palette colour or quoted #RRGGBB");
const TEXT_FACE: Arg = arg("face", FACE, "Typeface");
const SPACE_AFTER: Arg = arg(
    "space_after",
    Points(0, 144),
    "Extra spacing after this block",
);
const SHAPES: ValueType = Enum(&["rect", "pill", "circle", "diamond", "rounded", "ellipse"]);
const STROKE: Arg = arg(
    "stroke",
    Stroke,
    "Stroke width with a unit, such as 2pt (up to 64pt)",
);
const DASH: Arg = arg("dash", Enum(&["solid", "dashed", "dotted"]), "Line pattern");
const ARROWS: Arg = arg(
    "arrows",
    Enum(&["none", "start", "end", "both"]),
    "Arrowhead placement",
);
const OPACITY: Arg = arg("opacity", Opacity, "Opacity between 0 and 1");
const FILL: Arg = arg("fill", Ink, "Interior colour");
const PADDING: Arg = arg("padding", Length(0, 72), "Cell padding");
pub(super) const EDGE: Cmd = cmd!("edge", None, "Graph connections", "", TEXT_COLOR, STROKE);
pub(super) const HEADER: Cmd = cmd!(
    "header",
    None,
    "Table heading",
    "",
    arg("fill", Color, "Heading background"),
    TEXT_COLOR,
    TEXT_FACE
);
pub(super) const CELL: Cmd = cmd!(
    "cell",
    None,
    "Table cell",
    "",
    PADDING,
    TEXT_COLOR,
    TEXT_FACE
);

const PARAGRAPH_OPTIONS: &[Arg] = &[
    NAMED_STYLE,
    SIZE,
    LEADING,
    TEXT_ALIGN,
    TEXT_COLOR,
    arg(
        "space_after",
        Points(0, 144),
        "Extra spacing after the paragraph",
    ),
    arg(
        "keep_next",
        SWITCH,
        "Keep this paragraph with the next block",
    ),
    arg("widows", Integer(1, 16), "Minimum lines after a break"),
    arg("orphans", Integer(1, 16), "Minimum lines before a break"),
    arg("face", FACE, "Override the body typeface"),
    arg("lang", LanguageTag, "Override the document language"),
    SPAN,
];

const WITH_OPTIONS: &[Arg] = &[
    NAMED_STYLE,
    SIZE,
    LEADING,
    TEXT_ALIGN,
    TEXT_COLOR,
    TEXT_FACE,
    SPACE_AFTER,
    arg("keep_next", SWITCH, "Keep with the next block"),
    arg("widows", Integer(1, 16), "Minimum lines after a break"),
    arg("orphans", Integer(1, 16), "Minimum lines before a break"),
    arg("lang", LanguageTag, "Override the document language"),
    SPAN,
    FILL,
    STROKE,
    DASH,
    OPACITY,
    ARROWS,
    THICKNESS,
    arg("shape", SHAPES, "Node shape"),
    PADDING,
    arg("node_shape", SHAPES, "Default node shape"),
    arg("node_color", Color, "Default node colour"),
    arg("node_fill", Color, "Default node background"),
    arg(
        "node_stroke",
        Stroke,
        "Default node outline width with a unit, such as 1pt",
    ),
    arg("edge_color", Color, "Default edge colour"),
    arg(
        "edge_stroke",
        Stroke,
        "Default edge width with a unit, such as 1pt",
    ),
    arg("header_face", FACE, "Table heading typeface"),
    arg("cell_face", FACE, "Body cell typeface"),
    arg("header_fill", Color, "Table heading background"),
    arg("header_color", Color, "Table heading text"),
    arg("cell_color", Color, "Table cell text"),
];
pub(super) const BLOCKS: &[Cmd] = &[
    cmd!("let", None, "Bind a scoped value", " ${1:name} = ${2:1}",),
    cmd!(
        "fn",
        None,
        "Declare a pure function",
        " ${1:square}(x) = ${2:x * x}",
    ),
    cmd!(
        "define",
        Blocks,
        "Declare a reusable component",
        " ${1:note}(title) {\n    @paragraph(face: bold) { ${2:Heading} }\n    @content\n}",
    ),
    cmd!(
        "for",
        Blocks,
        "Repeat a block for each item",
        " ${1:i} in ${2:0..3} {\n    ${0}\n}",
    ),
    cmd!(
        "if",
        Blocks,
        "Conditionally include a block",
        " ${1:true} {\n    ${0}\n}",
    ),
    cmd!(
        "else",
        Blocks,
        "Choose the alternative branch",
        " {\n    ${0}\n}",
    ),
    cmd!(
        "style",
        Literal,
        "Declare reusable visual properties",
        "(${1:lead}) { size: ${2:14pt}, face: bold }",
        DECLARATION_NAME,
        arg("for", Identifier, "Restrict this style to a command"),
        EXTENDS
    ),
    cmd!(
        "theme",
        Literal,
        "Choose the document theme and override its roles",
        "(${1:default}) {\n    ${0}\n}",
        arg("name", Enum(&["default", "article-v1"]), "Built-in theme")
            .pos(0)
            .required()
    ),
    cmd!(
        "template",
        Literal,
        "Declare an article template",
        "(${1:paper}, extends: article-v1) { margin: ${2:18mm} }",
        DECLARATION_NAME,
        EXTENDS
    ),
    cmd!(
        "outline",
        None,
        "List labelled sections, figures or tables",
        "(${1:sections})",
        arg(
            "kind",
            Enum(&["sections", "figures", "tables"]),
            "List to generate"
        )
        .pos(0)
        .required(),
        arg(
            "pages",
            SWITCH,
            "Link page numbers with dotted leaders in a section outline"
        )
        .default("off"),
        arg(
            "depth",
            Enum(&["1", "2", "3"]),
            "Deepest section level to include"
        )
        .default("3")
    ),
    cmd!(
        "chapter",
        Inline,
        "Begin a numbered chapter",
        " { ${1:Title} }",
        NAMED_STYLE,
        SIZE,
        LEADING,
        TEXT_ALIGN,
        TEXT_COLOR,
        TEXT_FACE,
        SPACE_AFTER,
        ID
    ),
    cmd!(
        "appendix",
        Inline,
        "Begin a lettered appendix",
        " { ${1:Title} }",
        NAMED_STYLE,
        SIZE,
        LEADING,
        TEXT_ALIGN,
        TEXT_COLOR,
        TEXT_FACE,
        SPACE_AFTER,
        ID
    ),
    cmd!(
        "entry",
        None,
        "Index a labelled passage",
        r#"("${1:Term}", target: "${2:label}")"#,
        arg("term", String, "Index term").pos(0).required(),
        arg("target", Reference, "Label of the indexed passage").required()
    ),
    cmd!("index", None, "Print the linked subject index", "",),
    cmd!(
        "margin",
        Inline,
        "Place a note beside the preceding paragraph",
        " { ${1:Note} }",
    ),
    cmd!(
        "master",
        Literal,
        "Define a reusable page master",
        "(${1:report}) { columns: ${2:2}, gap: 6mm }",
        DECLARATION_NAME,
        EXTENDS
    ),
    cmd!(
        "grid",
        Blocks,
        "Arrange boxes in rows with shared track widths",
        "(columns: 2) {\n    @cell { ${1:Left} }\n    @cell { ${2:Right} }\n}",
        MASTER,
        NAMED_STYLE,
        WIDTHS,
        GAP,
        SPAN,
        arg("columns", Integer(1, 8), "Number of tracks"),
        arg(
            "regions",
            RegionList,
            "Rows of region names such as [[top, top], [a, b]]"
        )
    ),
    cmd!("content", None, "Insert a component body", "",),
    cmd!("columnbreak", None, "Advance to the next column", "",),
    cmd!(
        "page",
        None,
        "Set paper size and document typography",
        "(${1:A4})",
        MASTER,
        NAMED_STYLE,
        PAPER.default(super::DEFAULT_PAPER.name),
        ORIENTATION,
        PAPER_WIDTH,
        PAPER_HEIGHT,
        MARGIN,
        MARGIN_X,
        MARGIN_Y,
        arg("background", Color, "Paper colour behind all page content"),
        arg("header_left", StringOrOff, "Running header left region"),
        arg("header_center", StringOrOff, "Running header center region"),
        arg("header_right", StringOrOff, "Running header right region"),
        arg("footer_left", StringOrOff, "Running footer left region"),
        arg("footer_center", StringOrOff, "Running footer center region"),
        arg("footer_right", StringOrOff, "Running footer right region"),
        arg("font", Identifier, "Text family"),
        arg("math_font", Identifier, "Mathematics family"),
        arg("link_color", Color, "Hyperlink text colour"),
        arg("running_size", Points(6, 64), "Running text size"),
        arg("running_face", FACE, "Running text face"),
        arg(
            "running_gap",
            Points(0, 144),
            "Running baseline distance from the text block"
        ),
        arg("side_note", String, "Margin note"),
        arg("tab", String, "One uppercase tab letter A through Z"),
        arg(
            "template",
            Enum(&["article", "article-v1"]),
            "Pin the original article design. Omit to use the document theme"
        ),
        arg(
            "header",
            StringOrOff,
            "Running header with optional ${page} and ${pages}"
        ),
        arg(
            "footer",
            StringOrOff,
            "Running footer with optional ${page} and ${pages}"
        ),
        arg(
            "headwords",
            Enum(&["auto", "off"]),
            "Generate running headwords"
        )
        .default("off"),
        arg("optical", SWITCH, "Use optical margin alignment").default("off"),
        arg("face", FACE, "Body typeface").default("regular"),
        arg("byline_face", FACE, "Author typeface").default("regular"),
        arg("language", LanguageTag, "Document shaping language"),
        arg(
            "features",
            FeatureMap,
            "OpenType settings such as {liga: false, kern: true}"
        ),
        arg(
            "hyphenate",
            Enum(&["en-us", "off"]),
            "Hyphenation dictionary"
        )
        .default("off"),
        arg(
            "dropcap",
            Enum(&["2", "3"]),
            "Initial capital height in lines"
        ),
        arg("grid", Points(1, 842), "Baseline spacing")
    ),
    cmd!(
        "sources",
        Bibliography,
        "Supply local or inline BibTeX entries",
        r#"("${1:works.bib}")"#,
        arg(
            "path",
            AssetPath,
            "Project-relative .bib file instead of a body"
        )
        .pos(0)
    ),
    cmd!(
        "include",
        None,
        "Insert a project-relative manuscript",
        r#"("${1:chapter.notum}")"#,
        arg("path", AssetPath, "Project-relative .notum file")
            .pos(0)
            .required()
    ),
    cmd!(
        "title",
        Inline,
        "Set the manuscript title",
        " { ${1:Title} }",
        arg(
            "keywords",
            String,
            "Comma-separated terms describing the paper"
        ),
        arg(
            "short_title",
            String,
            "Short running title for LNCS submissions"
        ),
        arg("conference", String, "Conference name"),
        arg("date", String, "Conference or publication date"),
        arg("location", String, "Conference location"),
        arg("doi", String, "DOI of this paper"),
        arg("isbn", String, "ISBN of the proceedings"),
        NAMED_STYLE,
        SIZE,
        LEADING,
        TEXT_ALIGN,
        TEXT_COLOR,
        TEXT_FACE,
        SPACE_AFTER,
    ),
    cmd!(
        "author",
        Inline,
        "Add an author byline",
        " { ${1:Author} }",
        arg("affiliation", String, "Author's institution"),
        arg("department", String, "Department or organisational unit"),
        arg("city", String, "Affiliation city"),
        arg("country", String, "Affiliation country"),
        arg("email", String, "Author's email address"),
        arg("orcid", String, "ORCID iD with hyphens"),
        arg("corresponding", SWITCH, "Mark as a corresponding author").default("off"),
        NAMED_STYLE,
        SIZE,
        LEADING,
        TEXT_ALIGN,
        TEXT_COLOR,
        TEXT_FACE,
        SPACE_AFTER,
    ),
    cmd!(
        "abstract",
        Inline,
        "Introduce the paper",
        " { ${1:Summary} }",
        arg(
            "inset",
            Points(0, 144),
            "Inset on each side of the abstract"
        ),
        NAMED_STYLE,
        SIZE,
        LEADING,
        TEXT_ALIGN,
        TEXT_COLOR,
        TEXT_FACE,
        SPACE_AFTER,
    ),
    cmd!(
        "columns",
        Blocks,
        "Flow content through one to six columns",
        "(${1:2}, gap: ${2:6mm}) {\n    ${0}\n}",
        NAMED_STYLE,
        MASTER,
        WIDTHS,
        arg("count", COLUMNS, "Number of columns").pos(0).required(),
        arg("gap", MM, "Inter-column gutter").default("6mm"),
        arg("balance", SWITCH, "Balance the final columns")
    ),
    cmd!(
        "pagebreak",
        None,
        "Begin a page and optionally change paper, margins, columns or running text",
        "",
        PAPER,
        ORIENTATION,
        PAPER_WIDTH,
        PAPER_HEIGHT,
        MARGIN,
        MARGIN_X,
        MARGIN_Y,
        NAMED_STYLE,
        MASTER,
        WIDTHS,
        arg(
            "columns",
            COLUMNS,
            "Number of columns from this page onward"
        ),
        arg("gap", MM, "Inter-column gutter"),
        arg("balance", SWITCH, "Balance columns"),
        arg("header_left", StringOrOff, "Running header left region"),
        arg("header_center", StringOrOff, "Running header center region"),
        arg("header_right", StringOrOff, "Running header right region"),
        arg("footer_left", StringOrOff, "Running footer left region"),
        arg("footer_center", StringOrOff, "Running footer center region"),
        arg("footer_right", StringOrOff, "Running footer right region"),
        arg("header", StringOrOff, "Override or turn off the header"),
        arg("footer", StringOrOff, "Override or turn off the footer")
    ),
    cmd!(
        "section",
        Inline,
        "Start a numbered section",
        " { ${1:Heading} }",
        NAMED_STYLE,
        SIZE,
        LEADING,
        TEXT_ALIGN,
        TEXT_COLOR,
        TEXT_FACE,
        SPACE_AFTER,
        ID,
        arg("level", Enum(&["1", "2", "3"]), "Depth of heading").default("1")
    ),
    cmd!(
        "subsection",
        Inline,
        "Start a second-level heading",
        " { ${1:Heading} }",
        NAMED_STYLE,
        SIZE,
        LEADING,
        TEXT_ALIGN,
        TEXT_COLOR,
        TEXT_FACE,
        SPACE_AFTER,
        ID
    ),
    cmd!(
        "subsubsection",
        Inline,
        "Start a third-level heading",
        " { ${1:Heading} }",
        NAMED_STYLE,
        SIZE,
        LEADING,
        TEXT_ALIGN,
        TEXT_COLOR,
        TEXT_FACE,
        SPACE_AFTER,
        ID
    ),
    Cmd {
        name: "paragraph",
        body: BodyKind::Inline,
        description: "Style one paragraph",
        snippet: "@paragraph { ${1:Text} }",
        arguments: PARAGRAPH_OPTIONS,
    },
    Cmd {
        name: "with",
        body: BodyKind::Blocks,
        description: "Scope visual defaults to a block",
        snippet: "@with(size: ${1:12pt}) {\n    ${0}\n}",
        arguments: WITH_OPTIONS,
    },
    cmd!(
        "footnote",
        Inline,
        "Attach a note to the preceding paragraph",
        " { ${1:Note} }",
    ),
    cmd!(
        "list",
        Inline,
        "Write one item per line",
        "(${1:unordered}) {\n    ${2:Item}\n}",
        arg(
            "kind",
            Enum(&["unordered", "ordered"]),
            "Bullet or number markers"
        )
        .pos(0)
        .default("unordered"),
        arg(
            "markers",
            SWITCH,
            "Read a bullet or number at the start of each item"
        )
    ),
    cmd!(
        "code",
        Literal,
        "Preserve literal source and indentation",
        " {\n    ${0}\n}",
        arg("escaped", SWITCH, "Decode escaped braces and backslashes"),
        arg(
            "language",
            Identifier,
            "Language of the example, such as notum"
        ),
        NAMED_STYLE,
        arg("frame", SWITCH, "Draw a border and background").default("off"),
        arg("numbers", SWITCH, "Number the lines").default("off"),
        arg("highlight", SWITCH, "Colour Notum syntax").default("off"),
        arg("monospace", SWITCH, "Use the fixed-width face").default("off"),
        SIZE,
        LEADING,
        TEXT_COLOR,
        arg("fill", Color, "Background inside the frame"),
        arg("border", Color, "Border and line number colour"),
        SPACE_AFTER,
    ),
    cmd!(
        "theorem",
        Inline,
        "Number a statement",
        " { ${1:Statement} }",
        ID,
        NAMED_STYLE,
        SIZE,
        LEADING,
        TEXT_ALIGN,
        TEXT_COLOR,
        TEXT_FACE,
        SPACE_AFTER,
        arg("name", String, "Statement name"),
        arg("counter", Identifier, "Shared statement sequence"),
        arg(
            "numbering",
            Enum(&["document", "section", "division", "off"]),
            "Statement numbering"
        ),
        arg("tag", String, "Statement number override"),
        arg("title", String, "Parenthetical title")
    ),
    cmd!("proof", Inline, "Number a proof", " { ${1:Proof} }", ID),
    cmd!(
        "math",
        Math,
        "Declare notation or set shorthand mode",
        " {\n    @define ${1:name}() { ${2:x} }\n}",
        arg(
            "shorthand",
            SWITCH,
            "Enable shorthand instead of supplying declarations"
        )
    ),
    cmd!(
        "equation",
        Math,
        "Typeset a numbered display equation",
        " { ${1:x^2} }",
        ID,
        arg(
            "span",
            Enum(&["column", "all"]),
            "Constrain the display to a column or use the full width. Omit for automatic fitting",
        ),
        arg("tag", String, "Override the automatic equation number"),
        NAMED_STYLE,
        SIZE,
        SPACE_AFTER,
        arg("space_before", Points(0, 144), "Space above the display"),
        arg("tag_size", Points(6, 64), "Equation number size")
    ),
    cmd!(
        "row",
        Row,
        "Arrange boxes side by side",
        " {\n    @box { ${1:Left} }\n    @box { ${2:Right} }\n}",
        NAMED_STYLE,
        GAP,
        SPAN
    ),
    cmd!(
        "panel",
        Panel,
        "Arrange subfigures under a shared caption",
        "(caption: \"${1:Panel}\") {\n    @box { ${2:Left} }\n    @box { ${3:Right} }\n}",
        NAMED_STYLE,
        ID,
        CAPTION.required(),
        GAP,
        SPAN
    ),
    cmd!(
        "data",
        Data,
        "Declare inline pipe-separated data or a CSV source",
        "(id: ${1:values}) {\n    x | y\n    1 | 2\n}",
        arg("id", Identifier, "Dataset name").required(),
        arg(
            "source",
            AssetPath,
            "Project-relative .csv file instead of inline rows"
        )
    ),
    cmd!(
        "table",
        Table,
        "Typeset labelled tabular data",
        "(caption: \"${1:Table}\") {\n    A | B\n    1 | 2\n}",
        NAMED_STYLE,
        FLOAT,
        ID,
        SPAN,
        arg("caption", String, "Table caption"),
        arg(
            "note",
            String,
            "Inline note for a captioned table, including citations"
        ),
        DATA,
        arg(
            "align",
            AlignmentList,
            "Column alignments such as [left, decimal]"
        ),
        arg(
            "widths",
            TableWidths,
            "Column widths such as [40%, auto, 24mm]"
        ),
        PADDING,
        arg("header_face", FACE, "Table heading typeface"),
        arg("cell_face", FACE, "Body cell typeface"),
        arg("header_fill", Color, "Heading background"),
        arg("header_color", Color, "Heading text colour"),
        arg("cell_color", Color, "Body cell text colour"),
        arg(
            "rules",
            Enum(&["rows", "grid", "none", "header"]),
            "Rule placement"
        )
        .default("rows"),
        arg("stripe", SWITCH, "Shade alternate rows").default("off"),
        arg(
            "rich",
            SWITCH,
            "Format authored cells by default. Set false for literal cells"
        ),
        arg("escaped", SWITCH, "Decode escaped table delimiters").default("off"),
        arg("header", Enum(&["plain", "shaded"]), "Header treatment").default("plain")
    ),
    cmd!(
        "figure",
        Inline,
        "Place a PNG or SVG image with a caption",
        r#"("${1:image.svg}") { ${2:Caption} }"#,
        NAMED_STYLE,
        FLOAT,
        arg(
            "source",
            AssetPath,
            "Project-relative image file or inline data URI"
        )
        .pos(0)
        .required(),
        ID,
        CAPTION,
        HEIGHT,
        ALT,
        ALIGN.default("left"),
        SPAN,
        WIDTH.default("100%")
    ),
    cmd!(
        "chart",
        Chart,
        "Plot dataset columns",
        "(data: ${1:values}, caption: \"${2:Chart}\") {\n    @x(\"x\")\n    @series(\"y\")\n}",
        NAMED_STYLE,
        FLOAT,
        DATA.required(),
        CAPTION.required(),
        ID,
        ALT,
        ALIGN.default("left"),
        SPAN,
        WIDTH.default("100%"),
        arg(
            "type",
            Enum(&[
                "line", "bar", "scatter", "area", "step", "lollipop", "stacked"
            ]),
            "Default series mark"
        )
        .default("line"),
        arg("height", Millimetres(25, 250), "Chart height").default("52mm"),
        GRID,
        arg("legend", SWITCH, "Show series legend").default("on")
    ),
    cmd!(
        "graph",
        Graph,
        "Lay out a network diagram",
        " {\n    ${1:A} -> ${2:B}\n}",
        NAMED_STYLE,
        FLOAT,
        ID,
        CAPTION,
        HEIGHT,
        ALT,
        ALIGN,
        SPAN,
        WIDTH.default("100%"),
        DATA,
        arg(
            "layout",
            Enum(&[
                "layered",
                "layout-rs",
                "tree",
                "circular",
                "grid",
                "force",
                "manual"
            ]),
            "Node placement algorithm"
        )
        .default("layered"),
        arg(
            "direction",
            Enum(&["down", "right", "up", "left"]),
            "Direction of flow"
        )
        .default("down"),
        arg(
            "routing",
            Enum(&["straight", "curved", "orthogonal"]),
            "Edge routing"
        )
        .default("straight"),
        arg("spacing", Length(1, 512), "Node spacing").default("24pt"),
        arg("columns", Integer(1, 128), "Grid layout column count"),
        arg("node_shape", SHAPES, "Default node shape"),
        arg("node_color", Color, "Default node colour"),
        arg("node_fill", Color, "Default node background"),
        arg(
            "node_stroke",
            Stroke,
            "Default node outline width with a unit, such as 1pt"
        ),
        arg("edge_color", Color, "Default edge colour"),
        arg(
            "edge_stroke",
            Stroke,
            "Default edge width with a unit, such as 1pt"
        )
    ),
    cmd!(
        "draw",
        Draw,
        "Construct a technical drawing",
        " {\n    @circle((0, 0), ${1:10})\n}",
        arg("color", Ink, "Outline colour"),
        FILL,
        STROKE,
        DASH,
        ARROWS,
        OPACITY,
        NAMED_STYLE,
        FLOAT,
        arg("detail", Enum(&["normal", "high"]), "Drawing budget"),
        ID,
        CAPTION,
        HEIGHT,
        ALT,
        arg(
            "bleed",
            Enum(&["page", "spread", "left", "right"]),
            "Full-page art, a double-width sheet or one half of a panorama"
        ),
        ALIGN,
        SPAN,
        WIDTH.default("100%")
    ),
    cmd!(
        "plot",
        Plot,
        "Plot mathematical functions",
        " {\n    @function(${1:sin(x)})\n}",
        COLOR,
        THICKNESS,
        PLOT_DASH,
        NAMED_STYLE,
        FLOAT,
        ID,
        CAPTION,
        ALT,
        ALIGN,
        SPAN,
        WIDTH.default("100%"),
        GRID,
        arg("domain", Interval, "Closed horizontal interval").default("-10..=10"),
        arg("range", Interval, "Closed vertical interval").default("-2..=2"),
        arg("height", Length(60, 900), "Viewport height").default("50mm")
    ),
    cmd!(
        "bibliography",
        None,
        "List cited works at the end of the manuscript",
        "(style: ${1:ieee})",
        arg(
            "style",
            Enum(&["ieee", "apa"]),
            "Citation and bibliography style"
        )
        .default("ieee")
    ),
];

pub(super) const ROW: &[Cmd] = &[cmd!(
    "box",
    Blocks,
    "Place a box in a row",
    " {\n    ${0}\n}",
    BOX_WIDTH,
    arg("tracks", Integer(1, 8), "Number of adjacent tracks to span")
)];

pub(super) const GRID_ITEMS: &[Cmd] = &[
    cmd!(
        "cell",
        Blocks,
        "Place content in the next grid cell",
        " { ${0} }",
        arg("span", Integer(1, 8), "Number of tracks")
    ),
    cmd!(
        "region",
        Blocks,
        "Fill a named region",
        "(${1:name}) { ${0} }",
        arg("name", Identifier, "Region name").pos(0).required()
    ),
];

pub(super) const PANEL: &[Cmd] = &[
    cmd!(
        "box",
        Blocks,
        "Group content within a panel",
        " {\n    ${0}\n}",
        BOX_WIDTH,
        ID,
        CAPTION
    ),
    cmd!(
        "subfigure",
        Blocks,
        "Label one part of a panel",
        " {\n    ${0}\n}",
        BOX_WIDTH,
        ID,
        CAPTION
    ),
];

pub(super) const INLINE: &[Cmd] = &[
    cmd!(
        "footnote",
        Inline,
        "Insert a note at this position",
        "{${1:Note}}",
    ),
    cmd!(
        "ref",
        None,
        "Refer to a labelled element",
        r#"("${1:label}")"#,
        arg("label", Reference, "Target label").pos(0).required(),
        arg("text", String, "Alternative link text")
    ),
    cmd!(
        "link",
        Literal,
        "Link plain text to an HTTPS address",
        r#"("${1:https://example.org}") { ${2:Link} }"#,
        arg("url", String, "Absolute HTTPS URL").pos(0).required()
    ),
    cmd!(
        "literal",
        Literal,
        "Show Notum markup as text",
        " { ${1:Text} }",
    ),
];

pub(super) const TABLE: &[Cmd] = &[
    cmd!(
        "span",
        Inline,
        "Join adjacent columns in a rich table",
        "(${1:2}) { ${2:Cell} }",
        arg("count", Integer(2, 256), "Column count")
            .pos(0)
            .required()
    ),
    cmd!(
        "rows",
        Inline,
        "Join adjacent rows in a rich table",
        "(${1:2}) { ${2:Cell} }",
        arg("count", Integer(2, 256), "Row count").pos(0).required()
    ),
];

pub(super) const MATH: &[Cmd] = &[
    cmd!(
        "define",
        Math,
        "Define a mathematical command with up to nine named parameters",
        " ${1:name}() { ${2:x} }",
        arg("name", String, "Command name without a backslash")
            .pos(0)
            .required(),
        arg("args", Integer(0, 9), "Number of braced parameters").default("0")
    ),
    cmd!(
        "use",
        None,
        "Import a bundled notation library",
        r#"("${1:probability}")"#,
        arg(
            "library",
            Enum(&[
                "\"probability\"",
                "\"statistics\"",
                "\"algebra\"",
                "\"calculus\"",
                "\"vectors\"",
                "\"sets\"",
                "\"optimization\""
            ]),
            "Bundled notation library"
        )
        .pos(0)
        .required()
    ),
];

const FIELD: Arg = arg("field", DatasetColumn, "Dataset column name")
    .pos(0)
    .required();
const COLOR: Arg = arg("color", Color, "Series colour");
macro_rules! series {
    ($name:literal,$description:literal) => {
        cmd!(
            $name,
            None,
            $description,
            r#"("${1:field}")"#,
            FIELD,
            COLOR,
            NAMED_STYLE
        )
    };
}
pub(super) const CHART: &[Cmd] = &[
    cmd!(
        "x",
        None,
        "Choose the horizontal axis",
        r#"("${1:field}")"#,
        FIELD,
        arg("scale", Enum(&["category", "linear"]), "Horizontal scale").default("category")
    ),
    cmd!(
        "reference",
        None,
        "Draw a horizontal guide",
        r#"(y: ${1:0}, label: "${2:Reference}")"#,
        arg("y", Number, "Vertical value").required(),
        arg("label", String, "Guide label").required()
    ),
    series!("series", "Plot a column using the chart's default mark"),
    series!("line", "Connect values with straight segments"),
    series!("bar", "Draw categorical bars"),
    series!("scatter", "Mark individual observations"),
    series!("area", "Fill the area below the series"),
    series!("step", "Draw a step function"),
    series!("lollipop", "Show values on stems"),
    series!("stacked", "Stack categorical series"),
];

pub(super) const GRAPH: &[Cmd] = &[
    cmd!(
        "group",
        Graph,
        "Group graph elements",
        "(\"${1:Group}\") {\n    ${0}\n}",
        arg("label", MathLabel, "Group label").pos(0).required()
    ),
    cmd!(
        "node",
        Literal,
        "Declare or style a node",
        "(${1:A})",
        arg("id", Node, "Node identifier").pos(0).required(),
        arg("label", MathLabel, "Node label instead of a body"),
        arg(
            "shape",
            Enum(&["rect", "pill", "circle", "diamond", "rounded", "ellipse"]),
            "Node shape"
        )
        .default("rect"),
        NAMED_STYLE,
        TEXT_COLOR,
        arg("fill", Color, "Node background"),
        STROKE,
        arg("x", Length(0, 4096), "Horizontal position in manual layout"),
        arg("y", Length(0, 4096), "Vertical position in manual layout")
    ),
    cmd!(
        "edge",
        None,
        "Map dataset rows to edges",
        r#"(from: "${1:source}", to: "${2:target}")"#,
        arg("from", DatasetColumn, "Source column").required(),
        arg("to", DatasetColumn, "Destination column").required()
    ),
];

const DOMAIN: Arg = arg(
    "domain",
    Interval,
    "Closed interval for the independent variable",
);
const THICKNESS: Arg = arg(
    "thickness",
    Thickness,
    "Curve thickness with a unit, from 0.1pt to 10pt. Inherits the document theme",
);
const PLOT_DASH: Arg = arg("dash", Enum(&["solid", "dashed"]), "Line pattern").default("solid");
const X: Arg = arg("x", Expression, "Horizontal coordinate")
    .pos(0)
    .required();
const Y: Arg = arg("y", Expression, "Vertical coordinate")
    .pos(1)
    .required();
pub(super) const PLOT: &[Cmd] = &[
    cmd!(
        "area",
        None,
        "Fill between a function of x and a horizontal baseline",
        "(${1:sin(x)}, domain: ${2:0..=pi}, color: ${3:light-teal})",
        arg("y", Expression, "Function of x").pos(0).required(),
        arg("baseline", Expression, "Constant vertical coordinate").default("0"),
        DOMAIN,
        COLOR,
        NAMED_STYLE
    ),
    cmd!(
        "guide",
        None,
        "Draw a reference line at either x or y",
        "(x: ${1:1}, dash: dashed)",
        arg("x", Expression, "Vertical line at a constant x"),
        arg("y", Expression, "Horizontal line at a constant y"),
        COLOR,
        THICKNESS,
        NAMED_STYLE,
        PLOT_DASH
    ),
    cmd!(
        "function",
        None,
        "Plot y as a function of x",
        "(${1:sin(x)})",
        arg("y", Expression, "Function of x").pos(0).required(),
        DOMAIN,
        COLOR,
        THICKNESS,
        NAMED_STYLE,
        PLOT_DASH
    ),
    cmd!(
        "polar",
        None,
        "Plot radius as a function of angle",
        "(${1:cos(3*t)})",
        arg("radius", Expression, "Function of t").pos(0).required(),
        DOMAIN.default("0..=2*pi"),
        COLOR,
        THICKNESS,
        NAMED_STYLE,
        PLOT_DASH
    ),
    cmd!(
        "parametric",
        None,
        "Trace a curve parameterised by t",
        "(${1:cos(t)}, ${2:sin(t)})",
        X,
        Y,
        DOMAIN.default("0..=2*pi"),
        COLOR,
        THICKNESS,
        NAMED_STYLE,
        PLOT_DASH
    ),
    cmd!(
        "point",
        None,
        "Mark a position on the axes",
        "(${1:0}, ${2:0})",
        X,
        Y,
        NAMED_STYLE,
        COLOR
    ),
    cmd!(
        "label",
        None,
        "Place text at data coordinates",
        r#"(${1:0}, ${2:0}, "${3:Label}")"#,
        X,
        Y,
        arg("text", MathLabel, "Text or formula").pos(2).required()
    ),
];

const P: Arg = arg("start", Point, "Point name or coordinate pair")
    .pos(0)
    .required();
const Q: Arg = arg("second", Point, "Second point").pos(1).required();
const R: Arg = arg("third", Point, "Third point").pos(2).required();
const S: Arg = arg("end", Point, "End point").pos(3).required();
const RADIUS: Arg = arg("radius", Coordinate, "Radius").pos(1).required();
macro_rules! geometry {
    ($name:literal,$description:literal,$snippet:literal,$arrows:literal,$($args:expr),*)=>{
        cmd!($name,None,$description,$snippet,$($args,)*
            NAMED_STYLE, arg("color",Ink,"Outline colour from the active theme"),
            FILL,STROKE,OPACITY.default("1"),
            DASH.default("solid"), ARROWS.default($arrows))
    };
}

const PART_NAME: Arg = arg("name", Identifier, "Local name for terminal references");
const PART_POSITION: Arg = arg(
    "position",
    Enum(&["above", "below", "left", "right"]),
    "Label placement",
);
const PART_GAP: Arg = arg("gap", Coordinate, "Distance to the label centre");
const ROTATE: Arg = arg("rotate", Number, "Clockwise rotation in degrees").default("0");

macro_rules! electrical {
    ($name:literal,$description:literal,$snippet:literal,$($args:expr),+ $(,)?) => {
        cmd!($name, None, $description, $snippet, $($args),+,
            NAMED_STYLE, TEXT_COLOR, STROKE, OPACITY.default("1"))
    };
}

macro_rules! component {
    (between $name:literal, $description:literal $(, $extra:expr)* $(,)?) => {
        component!($name, $description, "(${1:A}, ${2:B})", P, Q, PART_NAME $(, $extra)*)
    };
    (at $name:literal, $description:literal, $snippet:literal $(, $extra:expr)* $(,)?) => {
        component!($name, $description, $snippet, PART_NAME.pos(0).required(),
            arg("center", Point, "Component centre").pos(1).required(), ROTATE $(, $extra)*)
    };
    ($name:literal,$description:literal,$snippet:literal,$($args:expr),+) => {
        electrical!($name, $description, $snippet, $($args),+,
            arg("mirror", SWITCH, "Reflect across the local horizontal axis").default("off"),
            arg("label", MathLabel, "Text or formula"), PART_POSITION, PART_GAP)
    };
}

pub(super) const DRAW: &[Cmd] = &[
    cmd!(
        "canvas",
        None,
        "Set the viewport",
        "(width: ${1:200}, height: ${2:110})",
        arg("width", Coordinate, "Canvas width").required(),
        arg("height", Coordinate, "Canvas height").required()
    ),
    cmd!(
        "point",
        None,
        "Define a named position",
        "(${1:A}, ${2:0}, ${3:0})",
        arg("name", Identifier, "New point name").pos(0).required(),
        arg("x", Coordinate, "Horizontal coordinate")
            .pos(1)
            .required(),
        arg("y", Coordinate, "Vertical coordinate")
            .pos(2)
            .required()
    ),
    cmd!(
        "label",
        None,
        "Place text or a formula",
        r#"(${1:A}, "${2:Label}")"#,
        P,
        arg("text", MathLabel, "Text or formula").pos(1).required(),
        SIZE,
        COLOR,
        arg(
            "rotate",
            Number,
            "Clockwise rotation about the label centre"
        )
        .default("0"),
        arg("gap", Coordinate, "Distance from anchor").default("10"),
        arg(
            "position",
            Enum(&["center", "above", "below", "left", "right"]),
            "Label placement"
        )
        .default("center")
    ),
    geometry!(
        "dimension",
        "Measure a segment",
        "(${1:A}, ${2:B})",
        "both",
        P,
        Q,
        arg("label", MathLabel, "Override the measured length"),
        arg("offset", Coordinate, "Distance from segment").default("14")
    ),
    geometry!(
        "path",
        "Draw a compound path in absolute points",
        r#"("${1:M 0 0 L 20 20}")"#,
        "none",
        arg("name", Identifier, "Save the geometry for reuse"),
        arg("segments", String, "M, L, Q, C and Z commands")
            .pos(0)
            .required()
    ),
    geometry!(
        "usepath",
        "Paint saved geometry with a translation",
        "(${1:motif})",
        "none",
        arg("name", Identifier, "Earlier path").pos(0).required(),
        arg("dx", Coordinate, "Horizontal offset"),
        arg("dy", Coordinate, "Vertical offset")
    ),
    cmd!(
        "mesh",
        None,
        "Paint a projected grid with one colour per face",
        r#"("${1:0,0 10,0;0,10 10,10}", "${2:teal}")"#,
        arg(
            "vertices",
            String,
            "Rows of x,y pairs separated by semicolons"
        )
        .pos(0)
        .required(),
        arg("colors", String, "Face colours in row order")
            .pos(1)
            .required(),
        STROKE,
        OPACITY.default("1")
    ),
    geometry!("line", "Draw a segment", "(${1:A}, ${2:B})", "none", P, Q),
    geometry!(
        "arrow",
        "Draw a directed segment",
        "(${1:A}, ${2:B})",
        "end",
        P,
        Q
    ),
    geometry!(
        "polyline",
        "Connect a chain of points",
        "(${1:A}, ${2:B})",
        "none",
        P,
        Q.variadic()
    ),
    geometry!(
        "polygon",
        "Close a chain of points",
        "(${1:A}, ${2:B}, ${3:C})",
        "none",
        P,
        Q,
        R.variadic()
    ),
    geometry!(
        "rect",
        "Mark opposite corners",
        "(${1:A}, ${2:B})",
        "none",
        P,
        Q,
        arg("radius", Coordinate, "Corner radius").default("0")
    ),
    geometry!(
        "dot",
        "Mark a point",
        "(${1:A})",
        "none",
        P,
        arg("radius", Coordinate, "Dot radius").default("2")
    ),
    geometry!(
        "circle",
        "Draw a circle",
        "(${1:A}, ${2:10})",
        "none",
        P,
        RADIUS
    ),
    geometry!(
        "ellipse",
        "Draw an ellipse",
        "(${1:A}, ${2:20}, ${3:10})",
        "none",
        P,
        arg("rx", Coordinate, "Horizontal radius").pos(1).required(),
        arg("ry", Coordinate, "Vertical radius").pos(2).required(),
        arg("rotate", Number, "Clockwise rotation in degrees").default("0")
    ),
    geometry!(
        "arc",
        "Draw a circular arc",
        "(${1:A}, ${2:20}, ${3:0}, ${4:90})",
        "none",
        P,
        RADIUS,
        arg("from", Number, "Start angle in degrees")
            .pos(2)
            .required(),
        arg("to", Number, "End angle in degrees").pos(3).required()
    ),
    geometry!(
        "quadratic",
        "Draw a quadratic Bézier",
        "(${1:A}, ${2:B}, ${3:C})",
        "none",
        P,
        Q,
        R
    ),
    geometry!(
        "bezier",
        "Draw a cubic Bézier",
        "(${1:A}, ${2:B}, ${3:C}, ${4:D})",
        "none",
        P,
        Q,
        R,
        S
    ),
    geometry!(
        "grid",
        "Draw a square grid",
        "(${1:A}, ${2:B})",
        "none",
        P,
        Q,
        arg("step", Coordinate, "Grid spacing").default("10")
    ),
    electrical!(
        "wire",
        "Connect a chain of points or terminals",
        "(${1:A}, ${2:B})",
        P,
        Q.variadic()
    ),
    electrical!("junction", "Join wires at a marked point", "(${1:A})", P),
    cmd!(
        "net",
        None,
        "Name and label a connection",
        "(${1:A}, ${2:VCC})",
        P,
        arg("name", Identifier, "Net name").pos(1).required(),
        TEXT_COLOR,
        PART_POSITION,
        PART_GAP
    ),
    electrical!(
        "ground",
        "Connect a terminal to ground",
        "(${1:A})",
        P,
        ROTATE
    ),
    component!(between "resistor", "Draw a resistor"),
    component!(between "capacitor", "Draw a capacitor"),
    component!(between "inductor", "Draw an inductor"),
    component!(between "battery", "Draw a battery with its positive terminal first"),
    component!(between "voltage", "Draw a voltage source with its positive terminal first"),
    component!(between "current", "Draw a current source pointing towards the second terminal"),
    component!(between "switch", "Draw a switch",
        arg("state", Enum(&["open", "closed"]), "Switch state").default("open")),
    component!(between "diode", "Draw a diode with its anode first"),
    component!(between "led", "Draw a light-emitting diode with its anode first"),
    component!(at "transistor", "Place a bipolar transistor", "(${1:Q1}, (${2:80}, ${3:40}), type: ${4:npn})",
        arg("type", Enum(&["npn", "pnp"]), "Transistor polarity").default("npn")),
    component!(at "mosfet", "Place a MOSFET", "(${1:M1}, (${2:80}, ${3:40}), type: ${4:nmos})",
        arg("type", Enum(&["nmos", "pmos"]), "Channel type").default("nmos")),
    component!(at "opamp", "Place an operational amplifier", "(${1:U1}, (${2:80}, ${3:40}))"),
    component!(at "gate", "Place a logic gate", "(${1:G1}, (${2:80}, ${3:40}), type: ${4:and})",
        arg("type", Enum(&["and", "or", "not", "nand", "nor", "xor", "xnor"]), "Logic function").default("and")),
];
