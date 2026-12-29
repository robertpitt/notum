//! Notum-native v0.1. Block commands start a line. Braces are balanced before
//! lowering display maths, and references are resolved after numbering.
//!
//! Resource limits per manuscript are 16 MiB of UTF-8, 32,768 blocks,
//! 262,144 nodes including inline runs, 65,536 table cells and as many
//! citation keys. Equations share 1 MiB of source with 64 KiB per expression.
//! Each command allows 32 named options of up to 16 KiB per value. Embedded
//! images occupy the positional argument and have separate asset limits.
#![forbid(unsafe_code)]
/// The project loader resolves this directive at a block boundary.
pub const INCLUDE_DIRECTIVE: &str = "@include requires a project root";
pub use notum_model::{
    Author, Bleed, Block, CellRun, CitationKey, Cite, CodeStyle, ColumnRegion, ColumnWidth,
    Container, Float, Inline, InlineFormat, InlineKind, ListItem, NodeId, PageChange, PageGeometry,
    Paper, ParsedPaper, Publication, Rgb, RunningText, Sources, Statement, StatementNumbering,
    Table, TableCell, TableRules, TextAlign, TextFace, text_size_pt, valid_https,
};
use notum_schema::DEFAULT_PAPER;
use notum_units::Unit;
use std::{
    collections::{BTreeMap, HashMap},
    fmt,
    ops::Range,
    path::{Component, Path},
};

type Result<T, E = String> = std::result::Result<T, E>;

const MAX_SOURCE: usize = 16 << 20;
pub const MAX_BLOCKS: usize = 32_768;
const MAX_NODES: usize = 262_144;
const MAX_COLUMNS: usize = 256;

// Count items before allocating their owned representations. A byte limit
// alone cannot bound the expansion of a dense run of cell or inline markers.
#[derive(Default)]
struct Budget {
    aliases: HashMap<String, Option<String>>,
    inline_notes: HashMap<usize, (usize, usize)>,
    chart_series: usize,
    graphs: usize,
    artworks: usize,
    cells: usize,
    cell_runs: usize,
    keys: usize,
    maths: usize,
    defs: notum_math_expand::Definitions,
    notation_remaining: usize,
    work_remaining: usize,
    error_position: Option<usize>,
}

/// A pipe-bounded alignment rule occupies a source line but no rendered row.
pub fn table_alignment_row(line: &str) -> bool {
    notum_syntax::shortcuts::pipe_row(line.trim())
        .is_some_and(|row| notum_syntax::shortcuts::alignment(&row[1..row.len() - 1]).is_some())
}

mod program;
pub use program::{check_include, uses_program};
mod notation;
use notation::Notation;
/// First syntax or reference failure. The half-open span selects a command,
/// inline construct or token in the original source. It can be empty at EOF.
/// Lines and columns start at 1. Columns count Unicode scalars, including tabs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    pub span: Range<usize>,
    pub line: usize,
    pub column: usize,
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ParseError {}

impl ParseError {
    fn at(src: &str, span: Range<usize>, message: impl Into<String>) -> Self {
        let before = &src[..span.start];
        let current = before.rsplit('\n').next().unwrap_or_default();
        Self {
            span,
            line: 1 + before.bytes().filter(|&b| b == b'\n').count(),
            column: 1 + current.chars().count(),
            message: message.into(),
        }
    }
    fn token(src: &str, start: usize, message: impl Into<String>) -> Self {
        let rest = &src[start..];
        let len = match rest.strip_prefix('@') {
            Some(name) => 1 + name.bytes().take_while(u8::is_ascii_alphabetic).count(),
            None if rest.starts_with('\\') => {
                1 + rest[1..]
                    .bytes()
                    .take_while(u8::is_ascii_alphabetic)
                    .count()
            }
            None => rest.chars().next().map_or(0, char::len_utf8),
        };
        Self::at(src, start..start + len, message)
    }
}

#[derive(Default)]
struct Args<'a> {
    first: Option<&'a str>,
    options: BTreeMap<&'a str, &'a str>,
}

fn quoted(s: &str) -> Result<&str> {
    s.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .filter(|s| !s.is_empty() && !s.contains('"'))
        .ok_or_else(|| format!("expected a quoted string, found {s}"))
}

fn language_tag(raw: &str) -> Result<String> {
    let tag = if raw.starts_with('"') {
        quoted(raw)?
    } else {
        raw
    };
    let mut parts = tag.split('-');
    let primary = parts.next().unwrap_or_default();
    if tag.len() > 63
        || !(2..=8).contains(&primary.len())
        || !primary.bytes().all(|b| b.is_ascii_alphabetic())
        || parts
            .any(|s| s.is_empty() || s.len() > 8 || !s.bytes().all(|b| b.is_ascii_alphanumeric()))
    {
        return Err("expected a language tag such as en or zh-Hant".into());
    }
    Ok(tag.to_owned())
}

fn text_face(value: &str) -> Result<TextFace> {
    match value {
        "regular" => Ok(TextFace::Regular),
        "italic" => Ok(TextFace::Italic),
        "bold" => Ok(TextFace::Bold),
        _ => Err("expected regular, italic or bold face".into()),
    }
}

fn feature_settings(raw: &str) -> Result<Vec<String>> {
    let mut features = Vec::new();
    let mut tags = std::collections::BTreeSet::new();
    let message = "expected an OpenType feature record such as {liga: 0, kern: 1}";
    let record = raw
        .strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))
        .ok_or(message)?;
    for entry in record.split(',') {
        let (tag, value) = entry.split_once(':').ok_or(message)?;
        let (tag, value) = (tag.trim(), value.trim());
        if tag.len() != 4
            || !tag.bytes().all(|b| b.is_ascii_alphanumeric())
            || !value.bytes().all(|b| b.is_ascii_digit())
            || value.parse::<u16>().is_err()
        {
            return Err(message.into());
        }
        if !tags.insert(tag) {
            return Err(format!("duplicate OpenType feature {tag}"));
        }
        if tags.len() > 32 {
            return Err("too many OpenType settings (maximum 32)".into());
        }
        features.push(format!("{tag}={value}"));
    }
    Ok(features)
}

fn asset(s: &str, suffix: &str) -> Result<String> {
    let name = quoted(s)?;
    if !name.ends_with(suffix)
        || !Path::new(name)
            .components()
            .all(|v| matches!(v, Component::Normal(_)))
    {
        return Err(format!("expected a project-relative {suffix} file"));
    }
    Ok(name.into())
}

fn quantity(value: &str, unit: &str) -> Result<f64> {
    if let Some(target) = Unit::from_suffix(unit) {
        return target.read(value).filter(|n| *n >= 0.).ok_or_else(|| {
            format!("expected a nonnegative length in pt, mm, cm, in or px, found {value}")
        });
    }
    value
        .strip_suffix(unit)
        .and_then(|n| n.parse::<f64>().ok())
        .filter(|n| n.is_finite() && *n >= 0.)
        .ok_or_else(|| format!("expected a positive value in {unit}, found {value}"))
}

// A centred 345 TeX-point text block on A4 (TeX uses 72.27 points/inch).
const DEFAULT_MARGIN_MM: f64 = (DEFAULT_PAPER.width_mm - 345. * 25.4 / 72.27) / 2.;

fn color(value: &str) -> Result<Rgb> {
    Rgb::parse(value)
        .ok_or_else(|| format!("expected a palette name or quoted #RRGGBB color, found {value}"))
}

fn typography(b: &mut Block, args: &mut Args<'_>, default_theme: bool) -> Result<()> {
    let base = text_size_pt(&b.kind, default_theme);
    b.size_pt = args.text_points("size", 6., 64., base)?;
    let size = b.size_pt.unwrap_or(base);
    b.text_align = match args.options.remove("text_align") {
        None => None,
        Some("center") => Some(TextAlign::Center),
        Some("left") => Some(TextAlign::Left),
        Some("right") => Some(TextAlign::Right),
        _ => return Err("expected text_align: left, center or right".into()),
    };
    if b.kind == "abstract" {
        b.inset_pt = args.text_points("inset", 0., 144., size)?;
    }
    b.leading_pt = args.text_points("leading", 6., 72., size)?;
    b.space_after_pt = args.text_points("space_after", 0., 144., size)?;
    b.color = args.options.remove("color").map(color).transpose()?;
    b.face = args.options.remove("face").map(text_face).transpose()?;
    Ok(())
}

/// The language selects highlighting rules. An unknown one prints plainly.
fn code_style(b: &mut Block, args: &mut Args<'_>) -> Result<()> {
    let notum = args.identifier("language")? == Some("notum");
    let style = CodeStyle {
        frame: args.switch("frame", "on")?,
        numbers: args.switch("numbers", "on")?,
        highlight: args.switch("highlight", "on")? && notum,
        monospace: args.switch("monospace", "on")?,
        fill: args.options.remove("fill").map(color).transpose()?,
        border: args.options.remove("border").map(color).transpose()?,
    };
    let base = text_size_pt("code", true);
    b.size_pt = args.text_points("size", 6., 64., base)?;
    let size = b.size_pt.unwrap_or(base);
    b.leading_pt = args.text_points("leading", 6., 72., size)?;
    b.space_after_pt = args.text_points("space_after", 0., 144., size)?;
    b.color = args.options.remove("color").map(color).transpose()?;
    b.code = (style != CodeStyle::default()).then_some(style);
    Ok(())
}

fn column_count(value: &str) -> Result<u8> {
    value
        .parse()
        .ok()
        .filter(|n| (1..=6).contains(n))
        .ok_or_else(|| "expected 1 to 6 columns".into())
}

fn list_items(raw: &str) -> Result<impl Iterator<Item = &str>> {
    let list = raw
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .ok_or("expected a list in square brackets")?;
    Ok(list.split(',').map(str::trim))
}

fn track_widths(args: &mut Args<'_>, count: u8) -> Result<Option<[f64; 6]>> {
    let Some(widths) = args.options.remove("widths") else {
        return Ok(None);
    };
    let mut shares = [0.; 6];
    let mut parts = list_items(widths)?;
    for share in &mut shares[..usize::from(count)] {
        let part = parts
            .next()
            .ok_or("expected one width percentage per column")?;
        *share = quantity(part, "%")? / 100.;
        if *share <= 0. {
            return Err("column widths must be positive percentages".into());
        }
    }
    if parts.next().is_some() || (shares.iter().sum::<f64>() - 1.).abs() > 1e-8 {
        return Err("expected one percentage per column, totalling 100%".into());
    }
    Ok(Some(shares))
}

fn check_columns(paper: PageGeometry, columns: u8, gap: f64) -> Result<()> {
    if 2. * paper.margin_x_mm + f64::from(columns - 1) * gap >= paper.width_mm {
        return Err("no room for columns after margins and gap".into());
    }
    Ok(())
}

fn is_literal(text: &str) -> bool {
    text.strip_prefix("@literal")
        .is_some_and(|tail| tail.trim_start().starts_with('{'))
}

fn starts_command(text: &str) -> bool {
    text.starts_with('@')
        && !text.starts_with("@ref(")
        && !text.starts_with("@link(")
        && !is_literal(text)
        && !notum_syntax::shortcuts::mention(text)
}

fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 512
        && key
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-.:".contains(&c))
}

impl<'a> Args<'a> {
    // Skip quoted values in one search. A single inline PNG may be much
    // larger than the rest of the manuscript.
    fn parse(input: &'a str) -> Result<(Self, usize)> {
        Self::delimited(input, ')', false)
    }

    fn delimited(input: &'a str, close: char, math_labels: bool) -> Result<(Self, usize)> {
        let mut args = Self::default();
        let mut start = 0;
        let mut cursor = 0;
        loop {
            let rest = &input[cursor..];
            if let Some(inside) = rest.strip_prefix('"') {
                let length = inside.find('"').ok_or("unterminated string")?;
                cursor += 2 + length;
                continue;
            }
            if math_labels && let Some(inside) = rest.strip_prefix('$') {
                let length = inside.find('$').ok_or("unterminated math label")?;
                cursor += 2 + length;
                continue;
            }
            let delimiter = rest
                .chars()
                .next()
                .ok_or_else(|| format!("missing {close} after arguments"))?;
            // A comma in a list or record separates items within one option.
            if matches!(delimiter, '[' | '{') {
                let end = if delimiter == '[' { b']' } else { b'}' };
                let length = notum_syntax::program::delimiter(&rest[1..], end)
                    .ok_or("unterminated list or record")?;
                cursor += 2 + length;
                continue;
            }
            if delimiter != ',' && delimiter != close {
                cursor += rest
                    .find(|c| {
                        matches!(c, '"' | ',' | '[' | '{')
                            || c == close
                            || (math_labels && c == '$')
                    })
                    .ok_or_else(|| format!("missing {close} after arguments"))?;
                continue;
            }
            let part = input[start..cursor].trim();
            if part.is_empty() {
                return Err("empty argument".into());
            }
            if start == 0 && (part.starts_with('"') || !part.contains(':')) {
                args.first = Some(part);
            } else {
                let (k, v) = part.split_once(':').ok_or("expected name: value")?;
                args.option(k.trim(), v.trim())?;
            }
            if delimiter == close {
                return Ok((args, cursor + 1));
            }
            cursor += 1;
            start = cursor;
        }
    }
    fn option(&mut self, key: &'a str, value: &'a str) -> Result<()> {
        if self.options.len() >= 32 {
            return Err("too many options (maximum 32)".into());
        }
        if key.len() > 64 || value.len() > 16 << 10 {
            return Err("option name or option value too long".into());
        }
        if self.options.insert(key, value).is_some() {
            return Err(format!("duplicate option {key}"));
        }
        Ok(())
    }
    fn required(&mut self) -> Result<&'a str> {
        self.first
            .take()
            .ok_or_else(|| "missing positional argument".into())
    }
    fn take(&mut self, name: &str, default: &'a str) -> &'a str {
        self.options.remove(name).unwrap_or(default)
    }
    fn quoted(&mut self, name: &str) -> Result<Option<&'a str>> {
        self.options.remove(name).map(quoted).transpose()
    }
    fn switch(&mut self, name: &str, enabled: &str) -> Result<bool> {
        match self.take(name, "off") {
            "off" => Ok(false),
            value if value == enabled => Ok(true),
            _ => Err(format!("expected {name}: {enabled} or off")),
        }
    }
    fn running_regions(&mut self) -> Result<[RunningText; 6]> {
        let regions = [
            self.running_text("header_left")?,
            self.running_text("header_center")?,
            self.running_text("header_right")?,
            self.running_text("footer_left")?,
            self.running_text("footer_center")?,
            self.running_text("footer_right")?,
        ];
        for (name, index) in [("header", 0), ("footer", 4)] {
            if self.options.contains_key(name) && !matches!(regions[index], RunningText::Inherit) {
                return Err(format!("duplicate {name} region"));
            }
        }
        Ok(regions)
    }
    fn points(&mut self, key: &str, min: f64, max: f64) -> Result<Option<f64>> {
        self.measured(key, min, max, None)
    }
    fn text_points(&mut self, key: &str, min: f64, max: f64, em_pt: f64) -> Result<Option<f64>> {
        self.measured(key, min, max, Some(em_pt))
    }
    fn measured(
        &mut self,
        key: &str,
        min: f64,
        max: f64,
        em_pt: Option<f64>,
    ) -> Result<Option<f64>> {
        self.options
            .remove(key)
            .map(|raw| {
                let points = match em_pt {
                    Some(base) => Unit::text_points(raw, base)
                        .ok_or_else(|| format!("expected a text length for {key}, found {raw}"))?,
                    None => quantity(raw, "pt")?,
                };
                if !(min..=max).contains(&points) {
                    return Err(format!("expected {key} from {min}pt to {max}pt"));
                }
                Ok(points)
            })
            .transpose()
    }
    fn identifier(&mut self, key: &str) -> Result<Option<&'a str>> {
        self.options
            .remove(key)
            .map(|v| {
                if v.len() <= 64
                    && v.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                    && v.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
                {
                    Ok(v)
                } else {
                    Err(format!("expected {key} identifier"))
                }
            })
            .transpose()
    }
    fn running_text(&mut self, name: &str) -> Result<RunningText> {
        Ok(match self.options.remove(name) {
            None => RunningText::Inherit,
            Some("off") => RunningText::Off,
            Some(value) => RunningText::Text(quoted(value)?.to_owned()),
        })
    }
    fn line_limit(&mut self, name: &str) -> Result<Option<u8>> {
        self.options
            .remove(name)
            .map(|value| {
                value
                    .parse()
                    .ok()
                    .filter(|n| (1..=16).contains(n))
                    .ok_or_else(|| format!("expected {name} from 1 to 16"))
            })
            .transpose()
    }
    fn span_all(&mut self, kind: &str) -> Result<bool> {
        match self.take("span", "column") {
            "column" => Ok(false),
            "all" => Ok(true),
            _ => Err(format!("expected {kind} span: all or column")),
        }
    }
    fn finish(self) -> Result<()> {
        if let Some(key) = self.first.or_else(|| self.options.keys().next().copied()) {
            return Err(format!("unexpected argument {key}"));
        }
        Ok(())
    }
}

mod table;
use table::table;
mod chart;
mod containers;

#[derive(Clone, Copy, PartialEq)]
enum BlockContext {
    Body,
    Box,
    Panel,
}

mod book;
mod graph;
mod inline;
mod metadata;
mod paper;
use notum_model::Dataset;

struct Parser<'a> {
    datasets: BTreeMap<&'a str, (Dataset, Range<usize>)>,
    rest: &'a str,
    line: usize,
    paper: Paper,
    setup: paper::PageSetup,
    source: &'a str,
    bodies: Vec<&'a str>,
    numbered_equations: usize,
    counts: BTreeMap<&'a str, usize>,
    labels: BTreeMap<String, (NodeId, String)>,
    active_columns: Option<(u8, f64)>,
    book: book::Book<'a>,
    budget: Budget,
    notation: Vec<(usize, Notation<'a>)>,
}

impl<'a> Parser<'a> {
    fn advance(&mut self, bytes: usize) {
        self.line += self.rest[..bytes].bytes().filter(|&b| b == b'\n').count();
        self.rest = &self.rest[bytes..];
    }

    fn trim(&mut self) {
        self.advance(self.rest.len() - self.rest.trim_start().len());
    }

    fn skip_space(&mut self) {
        self.trim();
        while self.rest.starts_with("//") {
            self.advance(self.rest.find('\n').unwrap_or(self.rest.len()));
            self.trim();
        }
    }

    fn open_body(&mut self, name: &str) -> Result<()> {
        self.trim();
        if !self.rest.starts_with('{') {
            return Err(format!("expected {{ after @{name}"));
        }
        self.advance(1);
        Ok(())
    }

    fn body(&mut self) -> Result<&'a str> {
        self.braced_body(false, false).map(str::trim)
    }

    fn braced_body(&mut self, list_comments: bool, allow_empty: bool) -> Result<&'a str> {
        self.trim();
        if !self.rest.starts_with('{') {
            return Err("expected a braced body".into());
        }
        let mut depth = 0usize;
        let mut escaped = false;
        let mut initial = true;
        let mut comment = false;
        for (i, c) in self.rest.bytes().enumerate() {
            if list_comments && i > 0 {
                if c == b'\n' {
                    initial = true;
                    comment = false;
                } else if initial && !c.is_ascii_whitespace() {
                    initial = false;
                    comment = self.rest.as_bytes()[i..].starts_with(b"//");
                }
                if comment {
                    continue;
                }
            }
            if escaped {
                escaped = false;
                continue;
            }
            if c == b'\\' {
                escaped = true;
                continue;
            }
            if c == b'{' {
                depth += 1;
                if depth > 256 {
                    return Err("braced body exceeds nesting limit of 256".into());
                }
            }
            if c == b'}' {
                depth -= 1;
                if depth == 0 {
                    let raw = &self.rest[1..i];
                    if !allow_empty && raw.trim().is_empty() {
                        return Err("empty command body".into());
                    }
                    self.advance(i + 1);
                    // Lists keep indentation and equations can end in escaped space.
                    return Ok(raw);
                }
            }
        }
        Err("missing closing brace".into())
    }

    // Keep the body raw for code. Only the outer formatting newlines
    // are elided. Inline code examples conventionally use one padding space.
    fn code_body(&mut self, escaped: bool) -> Result<String> {
        let body = self.braced_body(false, escaped)?;
        let value = if let Some((first, tail)) = body.split_once('\n')
            && first.trim().is_empty()
        {
            let trimmed = tail.trim_end_matches([' ', '\t']);
            trimmed
                .strip_suffix("\r\n")
                .or_else(|| trimmed.strip_suffix('\n'))
                .unwrap_or(tail)
        } else {
            body.strip_prefix(' ')
                .and_then(|s| s.strip_suffix(' '))
                .unwrap_or(body)
        };
        // Fenced blocks quote just the native delimiters. Decode once after
        // parsing the block, so braces and commands remain inert.
        if escaped {
            let mut out = String::with_capacity(value.len().min(256 * 1024));
            let mut chars = value.chars().peekable();
            while let Some(c) = chars.next() {
                if c == '\\' && matches!(chars.peek(), Some('{' | '}' | '\\')) {
                    out.push(chars.next().unwrap());
                } else {
                    out.push(c);
                }
                if out.len() > 256 * 1024 {
                    return Err("code block exceeds 256 KiB".into());
                }
            }
            return Ok(out);
        }
        if value.len() > 256 * 1024 {
            return Err("code block exceeds 256 KiB".into());
        }
        Ok(value.into())
    }

    fn list(&mut self, group: usize, ordered: bool, markers: bool) -> Result<()> {
        self.trim();
        let mut line = self.line;
        let start = self.rest;
        let body = self.braced_body(true, false)?;
        let first = body.as_ptr() as usize - start.as_ptr() as usize;
        line += start[..first].bytes().filter(|b| *b == b'\n').count();
        struct Level {
            indent: usize,
            ordered: bool,
            start: usize,
            index: usize,
        }
        let mut levels = Vec::<Level>::new();
        let mut ordinal = 0;
        for (row, literal) in body.lines().enumerate() {
            let text = literal.trim();
            if text.is_empty() || text.starts_with("//") {
                continue;
            }
            if self.paper.blocks.len() >= MAX_BLOCKS {
                return Err("too many blocks (maximum 32768)".into());
            }
            let (ordered, start, text) = if markers {
                let (marker, body) = text
                    .split_once(char::is_whitespace)
                    .ok_or("expected a list marker and text")?;
                let body = body.trim_start();
                if matches!(marker, "-" | "*" | "+") {
                    (false, 1, body)
                } else {
                    let number = marker
                        .strip_suffix('.')
                        .filter(|s| s.len() <= 9)
                        .and_then(|s| s.parse::<usize>().ok())
                        .ok_or("expected a bullet or a list number of at most nine digits")?;
                    (true, number, body)
                }
            } else {
                (ordered, 1, text)
            };
            let from = text.as_ptr() as usize - self.source.as_ptr() as usize;
            let span = from..from + text.len();
            let indent = literal
                .chars()
                .take_while(|c| c.is_whitespace())
                .map(|c| if c == '\t' { 4 } else { 1 })
                .sum::<usize>();
            if levels.is_empty() || indent > levels.last().unwrap().indent {
                if levels.len() == 8 {
                    self.budget.error_position = Some(text.as_ptr() as usize);
                    return Err("list nesting exceeds eight levels".into());
                }
                levels.push(Level {
                    indent,
                    ordered,
                    start,
                    index: 0,
                });
            } else {
                while levels.len() > 1 && levels.last().unwrap().indent > indent {
                    levels.pop();
                }
                // Existing generated lists may indent only the first line.
                if indent < levels[0].indent {
                    levels[0].indent = indent;
                }
                if levels.last().unwrap().indent != indent {
                    self.budget.error_position = Some(text.as_ptr() as usize);
                    return Err("list indentation must return to an earlier level".into());
                }
            }
            ordinal += 1;
            let depth = (levels.len() - 1) as u8;
            let level = levels.last_mut().unwrap();
            if level.ordered != ordered {
                *level = Level {
                    indent,
                    ordered,
                    start,
                    index: 0,
                };
            }
            level.index += 1;
            let index = level.index;
            let start = level.start;
            let prefix = if ordered {
                use std::fmt::Write;
                let mut prefix = String::new();
                let first = levels
                    .iter()
                    .rposition(|level| !level.ordered)
                    .map_or(0, |i| i + 1);
                for level in &levels[first..] {
                    write!(prefix, "{}.", level.start + level.index - 1).unwrap();
                }
                prefix.push(' ');
                prefix
            } else {
                "• ".into()
            };
            let b = Block {
                kind: if ordered {
                    "ordered-item"
                } else {
                    "unordered-item"
                }
                .into(),
                item: Some(ListItem {
                    group,
                    start,
                    index,
                    depth,
                    ordered,
                }),
                id: format!("list-{group}-item-{ordinal}"),
                line: Some(line + row),
                span,
                node: NodeId(self.paper.blocks.len() + 1),
                text: prefix.clone(),
                prefix,
                ..Block::default()
            };
            self.bodies.push(text);
            self.paper.blocks.push(b);
        }
        if ordinal == 0 {
            return Err("expected a list item".into());
        }
        Ok(())
    }

    fn paragraph(&mut self) -> &'a str {
        let mut len = 0;
        let mut in_citation = false;
        let mut formula = false;
        for line in self.rest.split_inclusive('\n') {
            let t = line.trim();
            if t.is_empty()
                || t.starts_with('}')
                || t.starts_with("//")
                || (!in_citation && starts_command(t))
            {
                break;
            }
            if let Some(start) = line.rfind("[@") {
                in_citation = !line[start..].contains(']');
            } else if in_citation && line.contains(']') {
                in_citation = false;
            }
            let mut braces = 0usize;
            let mut escaped = false;
            if (line.contains('}') || line.contains('$'))
                && let Some(before_close) = line.bytes().enumerate().position(|(i, byte)| {
                    if escaped {
                        escaped = false;
                        return false;
                    }
                    match byte {
                        b'\\' => escaped = true,
                        b'$' if formula || !notum_syntax::shortcuts::price(&line[i..]) => {
                            formula = !formula
                        }
                        b'{' if !formula => braces += 1,
                        b'}' if !formula && braces == 0 => return true,
                        b'}' if !formula => braces -= 1,
                        _ => {}
                    }
                    false
                })
            {
                len += before_close;
                break;
            }
            len += line.len();
            self.line += usize::from(line.ends_with('\n'));
        }
        let (s, rest) = self.rest.split_at(len);
        self.rest = rest;
        s
    }

    fn command(&mut self) -> Result<(&'a str, Args<'a>)> {
        // The recoverable editor grammar also accepts component identifiers
        // and incomplete options. Always use the strict block grammar here.
        self.advance(1);
        let end = self
            .rest
            .bytes()
            .take_while(u8::is_ascii_alphabetic)
            .count();
        let name = &self.rest[..end];
        if name == "include" {
            return Err(INCLUDE_DIRECTIVE.into());
        }
        if program::directive(name) || notum_schema::command(name).is_none() {
            return Err(format!("unknown command @{name}"));
        }
        self.advance(end);
        self.trim();
        let args = if self.rest.starts_with('(') {
            let (a, consumed) = Args::parse(&self.rest[1..])?;
            self.advance(1 + consumed);
            a
        } else {
            Args::default()
        };
        if matches!(
            name,
            "title"
                | "author"
                | "abstract"
                | "section"
                | "subsection"
                | "subsubsection"
                | "paragraph"
        ) && args.first.is_some()
        {
            return Err(format!(
                "put text in braces, e.g. @{name} {{ Text }}. Parentheses hold settings"
            ));
        }
        Ok((name, args))
    }

    fn page(&mut self, mut args: Args<'a>) -> Result<()> {
        self.paper.side_note = args.quoted("side_note")?.map(str::to_owned);
        if let Some(letter) = args.quoted("tab")? {
            if letter.len() != 1 || !letter.as_bytes()[0].is_ascii_uppercase() {
                return Err("expected one uppercase tab letter A through Z".into());
            }
            self.paper.tab = letter.chars().next();
        }
        if let Some(template) = args.options.remove("template") {
            if !matches!(template, "article" | "article-v1") {
                return Err("expected template: article or article-v1".into());
            }
            if self.counts.contains_key("theme") && self.paper.template == "default" {
                return Err("choose either @theme(default) or the article template".into());
            }
            self.paper.template = "article".into();
        }
        self.paper.running = args.running_regions()?;
        self.paper.font = args.identifier("font")?.unwrap_or_default().into();
        self.paper.math_font = args.identifier("math_font")?.unwrap_or_default().into();
        self.paper.background = args.options.remove("background").map(color).transpose()?;
        self.paper.link_color = args.options.remove("link_color").map(color).transpose()?;
        self.paper.running_size = args.points("running_size", 6., 64.)?;
        self.paper.running_face = args
            .options
            .remove("running_face")
            .map(text_face)
            .transpose()?;
        self.paper.running_gap = args.points("running_gap", 0., 144.)?;
        self.paper.running_head = match args.running_text("header")? {
            RunningText::Text(text) => Some(text),
            _ => None,
        };
        self.paper.running_foot = match args.running_text("footer")? {
            RunningText::Text(text) => Some(text),
            _ => None,
        };
        self.paper.headwords = args.switch("headwords", "auto")?;
        self.paper.optical = args.switch("optical", "on")?;
        self.paper.face = text_face(args.take("face", "regular"))?;
        self.paper.byline_face = text_face(args.take("byline_face", "regular"))?;
        self.paper.language = args
            .options
            .remove("language")
            .map(language_tag)
            .transpose()?;
        if let Some(raw) = args.options.remove("features") {
            self.paper.features = feature_settings(raw)?;
        }
        self.paper.hyphenate = args.switch("hyphenate", "en-us")?;
        if let Some(value) = args.options.remove("dropcap") {
            self.paper.dropcap = Some(match value {
                "2" => 2,
                "3" => 3,
                _ => return Err("expected dropcap: 2 or 3".into()),
            });
        }
        if let Some(value) = args.options.remove("grid") {
            let grid = quantity(value, "pt")?;
            if !(1.0..=842.0).contains(&grid) {
                return Err("expected a baseline grid from 1pt to 842pt".into());
            }
            self.paper.grid_pt = Some(grid);
        }
        self.setup.set_opening(&mut args, &mut self.paper)?;
        args.finish()
    }

    fn figure(
        &mut self,
        command: &str,
        args: &mut Args<'a>,
        b: &mut Block,
        body: &'a str,
        data: Option<Dataset>,
    ) -> Result<&'a str> {
        let prose;
        b.alt = args.quoted("alt")?.map(str::to_owned);
        b.graphic_align = match args.options.remove("align") {
            Some("left") => Some(0.),
            Some("center") => Some(0.5),
            Some("right") => Some(1.),
            None => None,
            _ => return Err("expected figure alignment left, center or right".into()),
        };
        if matches!(command, "figure" | "draw" | "graph")
            && let Some(value) = args.options.remove("height")
        {
            let points = quantity(value, "pt")?;
            if !(1.0..=2000.0).contains(&points) {
                return Err("expected graphic height from 1 to 2000 pt".into());
            }
            b.max_height_pt = Some(points);
        }
        b.span_all = args.span_all("figure")?;
        if matches!(command, "draw" | "plot") {
            self.budget.artworks += 1;
            let high_detail = command == "draw"
                && match args.take("detail", "normal") {
                    "high" => true,
                    "normal" => false,
                    _ => return Err("expected detail: normal or high".into()),
                };
            let limit = if high_detail { 262144 } else { 65536 };
            if self.budget.artworks > 64 || body.len() > limit {
                return Err(format!(
                    "maximum 64 drawings and plots, {} KiB each",
                    limit / 1024
                ));
            }
            prose = args.quoted("caption")?.unwrap_or_default();
            b.artwork = Some(artwork(
                args,
                &self.budget.artwork(body, limit)?,
                high_detail,
                command == "plot",
                self.paper.template == "default",
            )?);
        } else if command == "graph" {
            self.budget.graphs += 1;
            if self.budget.graphs > 64 {
                return Err("maximum 64 graphs per document".into());
            }
            prose = args.quoted("caption")?.unwrap_or_default();
            b.graph = Some(graph::parse(
                data,
                args,
                body,
                &mut self.budget,
                self.paper.template == "default",
            )?);
        } else if let Some(data) = data {
            prose = quoted(args.take("caption", ""))?;
            let chart = chart::chart(data, args, body)?;
            self.budget.chart_series += chart.series.len();
            if self.budget.chart_series > 64 {
                return Err("maximum 64 chart series per document".into());
            }
            b.chart = Some(chart);
        } else {
            let source = args.required()?;
            let image = quoted(source)?;
            let path = if image.starts_with("data:image/png;base64,")
                || image.starts_with("data:image/svg+xml;base64,")
            {
                image.to_owned()
            } else if image.ends_with(".svg") {
                asset(source, ".svg")?
            } else if image.ends_with(".png") {
                asset(source, ".png")?
            } else if !image.is_empty()
                && !image.contains([':', '\\'])
                && Path::new(image).extension().is_none()
            {
                asset(source, "")?
            } else {
                return Err("expected a PNG or SVG figure (.png or .svg)".into());
            };
            let percent = quantity(args.take("width", "100%"), "%")?;
            if percent <= 0. || percent > 100. {
                return Err("figure width must be above 0% and at most 100%".into());
            }
            b.image = Some((path, percent / 100.));
            prose = match args.quoted("caption")? {
                Some(_) if !body.is_empty() => {
                    return Err("supply the figure caption only once".into());
                }
                Some(caption) => caption,
                None => body,
            };
        }
        Ok(prose)
    }

    fn numbered(
        &mut self,
        b: &mut Block,
        command: &str,
        args: &mut Args<'a>,
        n: usize,
        context: BlockContext,
    ) -> Result<&'a str> {
        let name = b.kind.as_str();
        let mut prose = "";
        if matches!(name, "figure" | "table")
            && let Some(value) = args.options.remove("float")
        {
            b.float = match value {
                "here" => Float::Here,
                "top" => Float::Top,
                "next" => Float::Next,
                _ => return Err("expected float: here, top or next".into()),
            };
            if context != BlockContext::Body && b.float != Float::Here {
                return Err("cannot defer a float inside a box".into());
            }
        }
        let data = if command == "chart"
            || matches!(command, "graph" | "table") && args.options.contains_key("data")
        {
            let id = args.take("data", "");
            let (data, span) = self
                .datasets
                .get(id)
                .ok_or_else(|| format!("unknown dataset {id}"))?;
            b.data_span = Some(span.clone());
            Some(data.clone())
        } else {
            None
        };
        let body = if (name == "table" && data.is_some())
            || ((command == "chart" || command == "figure" && args.options.contains_key("caption"))
                && !self.rest.trim_start().starts_with('{'))
        {
            ""
        } else if name == "equation" {
            let raw = self.braced_body(false, false)?.trim_start();
            let trimmed = raw.trim_end();
            // Preserve one TeX control space without turning padding after
            // an escaped backslash (a row break) into another token.
            let slashes = trimmed.len() - trimmed.trim_end_matches('\\').len();
            if slashes % 2 == 1 && raw[trimmed.len()..].starts_with(' ') {
                &raw[..trimmed.len() + 1]
            } else {
                trimmed
            }
        } else {
            self.body()?
        };
        let label = match name {
            "theorem" => {
                prose = body;
                self.book.statement(args, b)?
            }
            "proof" => {
                prose = body;
                b.text = format!("Proof {n}. ");
                format!("Proof {n}")
            }
            "chapter" | "appendix" | "section" | "subsection" | "subsubsection" => {
                prose = body;
                if b.authored_label.is_none()
                    && let Some(key) = notum_syntax::shortcuts::heading_key(body)
                {
                    self.budget
                        .aliases
                        .entry(key)
                        .and_modify(|slot| *slot = None)
                        .or_insert_with(|| Some(b.id.clone()));
                }
                let (prefix, label) = self.book.heading(name, n)?;
                b.text = prefix;
                label
            }
            "table" => {
                b.span_all = args.span_all(name)?;
                let rows = match &data {
                    Some(Dataset::Inline(s)) => s.as_ref(),
                    Some(Dataset::Csv(_)) => {
                        return Err("tables require inline data".into());
                    }
                    None => body,
                };
                let content = table(rows, args, &mut self.budget, data.is_some(), b)?;
                if !content.caption.is_empty() {
                    b.text = format!("Table {n}. {}", content.caption);
                }
                if let Some(note) = args.quoted("note")? {
                    if content.caption.trim().is_empty()
                        || note.trim().is_empty()
                        || note.contains(['\n', '\r'])
                    {
                        return Err(
                            "a table note requires a caption and a nonempty single-line note"
                                .into(),
                        );
                    }
                    // The caption stays literal. The separate note can carry
                    // references with byte spans in the authored revision.
                    b.text.push(' ');
                    prose = note.trim();
                }
                b.table = Some(content);
                format!("Table {n}")
            }
            "figure" => {
                if command == "draw"
                    && let Some(mode) = args.options.remove("bleed")
                {
                    if context != BlockContext::Body
                        || self
                            .paper
                            .blocks
                            .last()
                            .is_some_and(|prev| prev.kind != "pagebreak")
                    {
                        return Err(
                            "a bleed drawing must open the document or follow @pagebreak".into(),
                        );
                    }
                    if b.float != Float::Auto
                        || ["caption", "width", "height", "align", "span"]
                            .iter()
                            .any(|k| args.options.contains_key(k))
                    {
                        return Err(
                            "a bleed drawing takes alt text and no caption, float or sizing options"
                                .into(),
                        );
                    }
                    b.bleed = Some(match mode {
                        "page" => Bleed::Page,
                        "spread" if self.setup.size.width_mm > 250. => {
                            return Err("a double-width spread exceeds 500mm".into());
                        }
                        "spread" => Bleed::Spread,
                        "left" => Bleed::Left,
                        "right" => Bleed::Right,
                        _ => return Err("expected bleed: page, spread, left or right".into()),
                    });
                }
                prose = self.figure(command, args, b, body, data)?;
                if b.bleed.is_none() {
                    b.text = format!("Figure {n}. ");
                } else if b.alt.as_deref().is_none_or(|a| a.trim().is_empty()) {
                    return Err("supply alt text for full-page artwork".into());
                }
                format!("Figure {n}")
            }
            "equation" => {
                b.auto_span = !args.options.contains_key("span");
                b.span_all = args.span_all("equation")?;
                let base = text_size_pt("equation", true);
                b.size_pt = args.text_points("size", 6., 64., base)?;
                let size = b.size_pt.unwrap_or(base);
                b.tag_size_pt = args.text_points("tag_size", 6., 64., size)?;
                b.space_before_pt = args.text_points("space_before", 0., 144., size)?;
                b.space_after_pt = args.text_points("space_after", 0., 144., size)?;
                let expr = self.budget.equation(body)?;
                let tree = notum_math_syntax::display_tree(&expr, n)
                    .map_err(|e| self.budget.math_error(body, e))?;
                if tree.root().attribute("data-unnumbered").is_some() {
                    if b.authored_label.is_some() || args.options.contains_key("tag") {
                        return Err("an unnumbered equation cannot have a label or tag".into());
                    }
                } else {
                    self.numbered_equations += 1;
                    b.note = notation::tag(&tree, args, self.numbered_equations)?;
                }
                b.text = tree.mathml().to_owned();
                self.budget.retain_notation(b, body, &tree);
                b.display_tree = Some(tree);
                format!("Equation {}", b.note)
            }
            _ => return Err(format!("unknown command @{name}")),
        };
        // Panel graphics receive their final id and letter as a group.
        if (context != BlockContext::Panel || b.kind != "figure")
            && !(b.kind == "equation" && b.note.is_empty())
        {
            self.labels.insert(b.id.clone(), (b.node, label));
        }
        Ok(prose)
    }

    fn block(&mut self, inside: bool, context: BlockContext) -> Result<()> {
        let start = self.line;
        let offset = self.source.len() - self.rest.len();
        let (command, mut args) = if starts_command(self.rest) {
            self.command()?
        } else {
            ("p", Args::default())
        };
        if context != BlockContext::Body
            && !matches!(
                command,
                "p" | "paragraph"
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
            )
        {
            return Err(format!("@{command} is not supported in a box"));
        }
        let name = match command {
            "section" => match args.take("level", "1") {
                "1" => "section",
                "2" => "subsection",
                "3" => "subsubsection",
                _ => return Err("expected heading level 1, 2 or 3".into()),
            },
            "chart" | "graph" | "draw" | "plot" => "figure",
            _ => command,
        };
        let count = self.counts.entry(name).or_default();
        *count += 1;
        let n = *count;
        if n > 1
            && matches!(
                name,
                "page" | "theme" | "sources" | "title" | "bibliography" | "index"
            )
        {
            return Err(format!("duplicate @{name}"));
        }
        if self
            .paper
            .blocks
            .last()
            .is_some_and(|b| b.kind == "bibliography")
        {
            return Err("@bibliography must end the paper".into());
        }
        // Opening blocks cannot follow body content, so the last block
        // suffices even when a manuscript has many authors.
        let body_started = self
            .paper
            .blocks
            .last()
            .is_some_and(|b| !matches!(b.kind.as_str(), "title" | "byline" | "abstract"));
        // A full-page cover is a background for its semantic title. No
        // intervening content or later page may reopen the title region.
        let cover = self
            .paper
            .blocks
            .first()
            .is_some_and(|b| b.bleed == Some(Bleed::Page));
        let cover_title = name == "title" && cover && self.paper.blocks.len() == 1;
        if matches!(name, "page" | "sources" | "title" | "author" | "abstract")
            && (!self.paper.column_regions.is_empty()
                || (body_started && !cover_title)
                || (cover && matches!(name, "page" | "sources")))
        {
            return Err(format!(
                "@{name} belongs before the body. Use @title {{ Title }} before your first # section"
            ));
        }
        let authored_label = match name {
            "entry" => {
                if self.counts.contains_key("index") {
                    return Err("@entry must precede @index".into());
                }
                let span = offset..self.source.len() - self.rest.len();
                return self.book.entry(args, n, span);
            }
            "index" => {
                args.finish()?;
                return self.index(offset, start);
            }
            "math" => {
                if let Some(mode) = args.options.remove("shorthand") {
                    args.finish()?;
                    return self.notation(Notation::Shorthand(match mode {
                        "on" => true,
                        "off" => false,
                        _ => return Err("expected shorthand: on or off".into()),
                    }));
                }
                args.finish()?;
                let declarations = self.body()?;
                return self.notation(Notation::Load(declarations));
            }
            "row" | "panel" => {
                return self.container(args, name == "panel", inside, offset, start);
            }
            "data" => {
                let id = args.take("id", "");
                if !valid_key(id) || self.datasets.contains_key(id) {
                    return Err(format!("invalid or duplicate dataset {id}"));
                }
                let data = if let Some(path) = args.options.remove("source") {
                    Dataset::Csv(asset(path, ".csv")?)
                } else {
                    let rows = self.body()?;
                    if rows.len() > 1 << 20 {
                        return Err("dataset exceeds 1 MiB".into());
                    }
                    Dataset::Inline(rows.into())
                };
                args.finish()?;
                self.datasets
                    .insert(id, (data, offset..self.source.len() - self.rest.len()));
                return Ok(());
            }
            "theme" => {
                if inside || self.counts.contains_key("page") || !self.paper.blocks.is_empty() {
                    return Err("@theme belongs before @page and document content".into());
                }
                match args.required()? {
                    "default" => {}
                    "article-v1" => {
                        self.paper.template = "article".into();
                        self.paper.margin_mm = 20.;
                    }
                    _ => return Err("expected @theme(default) or @theme(article-v1)".into()),
                }
                return args.finish();
            }
            "page" => return self.page(args),
            "sources" => {
                self.paper.sources = Some(match args.first.take() {
                    Some(file) => Sources::File(asset(file, ".bib")?),
                    None => Sources::Inline(self.body()?.into()),
                });
                return args.finish();
            }
            "columns" => {
                if inside {
                    return Err("nested @columns are not supported".into());
                }
                let columns = column_count(args.required()?)?;
                let widths = track_widths(&mut args, columns)?;
                let gap_mm = quantity(args.take("gap", "6mm"), "mm")?;
                let balance =
                    !args.options.contains_key("balance") || args.switch("balance", "on")?;
                check_columns(self.setup.geometry(&self.paper), columns, gap_mm)?;
                args.finish()?;
                self.open_body("columns")?;
                self.active_columns = Some((columns, gap_mm));
                self.paper.column_regions.push(ColumnRegion {
                    blocks: self.paper.blocks.len()..self.paper.blocks.len(),
                    columns,
                    gap_mm,
                    balance,
                    widths,
                });
                return Ok(());
            }
            "list" => {
                let ordered = match args.first.take().unwrap_or("unordered") {
                    "ordered" => true,
                    "unordered" => false,
                    _ => return Err("expected ordered or unordered list".into()),
                };
                let markers = args.switch("markers", "on")?;
                args.finish()?;
                return self.list(n, ordered, markers);
            }
            "box" | "subfigure" => return Err(format!("unknown command @{name}")),
            "chapter" | "appendix" | "section" | "subsection" | "subsubsection" | "theorem"
            | "proof" | "figure" | "equation" | "table" => {
                args.options.remove("id").map(label_key).transpose()?
            }
            _ => None,
        };
        let mut prose = "";
        let mut b = Block {
            kind: match name {
                "author" => "byline",
                "paragraph" => "p",
                _ => name,
            }
            .into(),
            line: Some(start),
            node: NodeId(self.paper.blocks.len() + 1),
            authored_label: authored_label.map(str::to_owned),
            id: authored_label.map_or_else(|| format!("{name}-{n}"), str::to_owned),
            ..Block::default()
        };
        match name {
            "bibliography" => {
                let style = args.take("style", "ieee");
                if !matches!(style, "ieee" | "apa") {
                    return Err("expected ieee or apa".into());
                }
                self.paper.style = style.into();
                self.paper.full_width_references = !inside;
                b.text = "References".into();
            }
            "title" | "author" | "abstract" => {
                typography(&mut b, &mut args, self.paper.template == "default")?;
                if name == "author" {
                    b.author = args.author()?;
                } else if name == "title" {
                    self.paper.publication = args.publication()?;
                }
                prose = self.body()?;
            }
            "chapter" | "appendix" | "section" | "subsection" | "subsubsection" => {
                typography(&mut b, &mut args, self.paper.template == "default")?;
                prose = self.numbered(&mut b, command, &mut args, n, context)?;
            }
            "p" => prose = self.paragraph().trim(),
            "code" => {
                code_style(&mut b, &mut args)?;
                b.text = self.code_body(args.switch("escaped", "on")?)?
            }
            "pagebreak" | "columnbreak" => {
                if self
                    .paper
                    .blocks
                    .last()
                    .is_none_or(|b| matches!(b.kind.as_str(), "pagebreak" | "columnbreak"))
                {
                    return Err(format!("expected content before @{name}"));
                }
                let (columns, gap) = self
                    .active_columns
                    .unwrap_or((self.paper.columns, self.paper.gap_mm));
                if name == "columnbreak" {
                    if columns < 2 {
                        return Err("@columnbreak requires multiple columns".into());
                    }
                } else {
                    b.new_columns = args
                        .options
                        .remove("columns")
                        .map(column_count)
                        .transpose()?;
                    let before = self.setup.geometry(&self.paper);
                    let sheet = self.setup.apply(&mut args, &self.paper)?;
                    let change = PageChange {
                        geometry: (sheet != before).then_some(sheet),
                        running: args.running_regions()?,
                        widths: track_widths(&mut args, b.new_columns.unwrap_or(columns))?,
                        gap_mm: args
                            .options
                            .remove("gap")
                            .map(|s| quantity(s, "mm"))
                            .transpose()?,
                        balance: args
                            .options
                            .contains_key("balance")
                            .then(|| args.switch("balance", "on"))
                            .transpose()?,
                        header: args.running_text("header")?,
                        footer: args.running_text("footer")?,
                    };
                    let columns = b.new_columns.unwrap_or(columns);
                    let gap = change.gap_mm.unwrap_or(gap);
                    check_columns(sheet, columns, gap)?;
                    self.active_columns = Some((columns, gap));
                    b.page_change = Some(Box::new(change));
                }
            }
            "paragraph" => {
                typography(&mut b, &mut args, self.paper.template == "default")?;
                b.keep_next = args.switch("keep_next", "on")?;
                b.widows = args.line_limit("widows")?;
                b.orphans = args.line_limit("orphans")?;
                b.language = args.options.remove("lang").map(language_tag).transpose()?;
                b.span_all = args.span_all(name)?;
                prose = self.body()?;
            }
            "margin" | "footnote" => {
                if self
                    .paper
                    .blocks
                    .last()
                    .is_none_or(|b| b.kind != "p" || b.container.is_some())
                {
                    return Err(format!("@{name} must immediately follow a paragraph"));
                }
                prose = self.body()?;
                if name == "footnote" {
                    b.note = n.to_string();
                } else if prose.trim().is_empty() {
                    return Err("expected margin note text".into());
                }
            }
            _ => prose = self.numbered(&mut b, command, &mut args, n, context)?,
        }
        args.finish()?;
        let end = self.source.len() - self.rest.len();
        let len = self.source[offset..end].trim_end().len();
        b.span = offset..offset + len;
        if !prose.is_empty() {
            b.prefix = b.text.clone();
        }
        let notes = b.kind == "p" && prose.contains("@footnote");
        self.bodies.push(prose);
        self.paper.blocks.push(b);
        if notes {
            self.inline_notes(prose, context, start)?;
        }
        Ok(())
    }
}

/// Parse and number an article. Resolve document labels independently of BibTeX keys.
pub fn parse(source: &str) -> Result<Paper> {
    // Keep the original string API isolated from the compiler's typed path.
    use std::fmt::Write;
    let mut paper = parse_spanned(source).map_err(|e| e.to_string())?.paper;
    for block in &mut paper.blocks {
        if block.inlines.is_empty() {
            continue;
        }
        let text = &mut block.text;
        text.clear();
        text.push_str(&block.prefix);
        for run in &block.inlines {
            match &run.kind {
                InlineKind::Text(value) | InlineKind::Literal(value) => text.push_str(value),
                InlineKind::Strong(value) => write!(text, "**{value}**").unwrap(),
                InlineKind::Emphasis(value) => write!(text, "*{value}*").unwrap(),
                InlineKind::Reference { target, label, .. } => {
                    write!(text, "~{target}~{label}").unwrap()
                }
                InlineKind::External { label, .. } => text.push_str(label),
                InlineKind::Footnote(_) => {}
                InlineKind::Citation(_) => text.push_str("{cite}"),
                InlineKind::Math(i) => write!(text, "~math:{i}~").unwrap(),
            }
        }
    }
    Ok(paper)
}

/// Parse a complete UTF-8 manuscript with source locations. No assets are read.
/// The source remains owned by the caller. Use the same revision for slicing.
pub fn parse_spanned(source: &str) -> Result<ParsedPaper, ParseError> {
    program::parse(source, None)
}

/// Strict grammar for text already expanded by notum-program.
pub fn parse_expanded(source: &str) -> Result<ParsedPaper, ParseError> {
    lower(source)
}

/// Lower the exact authored snapshot, sharing its syntax and program expansion.
pub fn parse_revision(revision: &notum_program::Revision<'_>) -> Result<ParsedPaper, ParseError> {
    program::parse(revision.syntax().source(), Some(revision))
}

/// Keep the recoverable tree even when strict lowering fails. Construct both
/// together so ranges from a stale revision can never reach the lowerer.
pub fn parse_with_syntax(
    file: notum_diagnostics::FileId,
    source: &str,
) -> (notum_syntax::Tree, Result<ParsedPaper, ParseError>) {
    let revision = notum_program::Revision::parse(file, source);
    let result = parse_revision(&revision);
    (revision.into_tree(), result)
}

mod markdown_input;
pub use markdown_input::parse_markdown;

fn default_paper() -> Paper {
    Paper {
        publication: Publication::default(),
        column_regions: vec![],
        width_mm: DEFAULT_PAPER.width_mm,
        height_mm: DEFAULT_PAPER.height_mm,
        side_note: None,
        tab: None,
        grid_pt: None,
        dropcap: None,
        hyphenate: false,
        template: "default".into(),
        running_head: None,
        running_foot: None,
        balance: true,
        headwords: false,
        optical: false,
        face: TextFace::Regular,
        byline_face: TextFace::Regular,
        features: Vec::new(),
        language: None,
        font: String::new(),
        math_font: String::new(),
        background: None,
        link_color: None,
        margin_y_mm: None,
        running: Default::default(),
        running_size: None,
        running_face: None,
        running_gap: None,
        margin_mm: DEFAULT_MARGIN_MM,
        gap_mm: 6.,
        columns: 1,
        widths: None,
        sources: None,
        style: "ieee".into(),
        blocks: vec![],
        full_width_references: false,
    }
}

fn validate_source(source: &str) -> Result<(), ParseError> {
    if source.len() > MAX_SOURCE {
        return Err(ParseError::at(source, 0..0, "manuscript exceeds 16 MiB"));
    }
    // A non-short-circuit byte scan lets LLVM check many ASCII controls at
    // once. Only invalid input needs a second pass to locate the first one.
    let forbidden = |b: u8| (b < b' ') & !matches!(b, b'\t' | b'\r' | b'\n');
    let controls = source.bytes().fold(false, |bad, b| bad | forbidden(b));
    let first = if controls {
        source.bytes().position(forbidden)
    } else {
        None
    };
    // These are the only two additional XML exclusions in valid UTF-8.
    if let Some(i) = [first, source.find('\u{fffe}'), source.find('\u{ffff}')]
        .into_iter()
        .flatten()
        .min()
    {
        return Err(ParseError::token(
            source,
            i,
            "remove character forbidden in XML",
        ));
    }
    Ok(())
}

fn lower(source: &str) -> Result<ParsedPaper, ParseError> {
    validate_source(source)?;
    let mut p = Parser {
        datasets: BTreeMap::new(),
        budget: Budget {
            work_remaining: 16 << 20,
            notation_remaining: MAX_SOURCE,
            defs: notum_math_expand::Definitions::notum(),
            ..Default::default()
        },
        notation: Vec::new(),
        source,
        bodies: Vec::new(),
        rest: source,
        line: 1,
        active_columns: None,
        setup: Default::default(),
        numbered_equations: 0,
        book: book::Book::default(),
        counts: BTreeMap::new(),
        labels: BTreeMap::new(),
        paper: default_paper(),
    };
    let mut open = None;
    loop {
        p.skip_space();
        if p.rest.is_empty() {
            break;
        }
        let start = source.len() - p.rest.len();
        if p.rest.starts_with('}') {
            let Some((_, outer)) = open.take() else {
                return Err(ParseError::token(source, start, "unexpected closing brace"));
            };
            let region = p.paper.column_regions.last_mut().unwrap();
            region.blocks.end = p.paper.blocks.len();
            if region.blocks.is_empty() {
                return Err(ParseError::token(
                    source,
                    start,
                    "expected content inside @columns",
                ));
            }
            if p.paper
                .blocks
                .last()
                .is_some_and(|b| b.kind == "columnbreak")
            {
                return Err(ParseError::token(
                    source,
                    start,
                    "expected content after @columnbreak",
                ));
            }
            p.active_columns = outer;
            p.advance(1);
            p.notation(Notation::Leave)
                .map_err(|e| ParseError::token(source, start, e))?;
            continue;
        }
        let before = p.paper.column_regions.len();
        let outer = p.active_columns;
        if p.paper.blocks.len() >= MAX_BLOCKS {
            return Err(ParseError::token(
                source,
                start,
                "too many blocks (maximum 32768)",
            ));
        }
        p.block(open.is_some(), BlockContext::Body).map_err(|e| {
            ParseError::token(source, p.budget.error_at(source).unwrap_or(start), e)
        })?;
        if before < p.paper.column_regions.len() {
            p.notation(Notation::Enter)
                .map_err(|e| ParseError::token(source, start, e))?;
            open = Some((start, outer));
        }
    }
    if let Some((start, _)) = open {
        return Err(ParseError::token(
            source,
            start,
            "missing closing brace for @columns",
        ));
    }
    if let Some(last) = p
        .paper
        .blocks
        .last()
        .filter(|b| matches!(b.kind.as_str(), "pagebreak" | "columnbreak"))
    {
        return Err(ParseError::token(
            source,
            last.span.start,
            format!("expected content after @{}", last.kind),
        ));
    }
    if let Some(offset) = p.book.unplaced() {
        return Err(ParseError::token(
            source,
            offset,
            "@entry requires a following @index",
        ));
    }
    if p.paper.blocks.is_empty() {
        return Err(ParseError::token(
            source,
            source.len(),
            "expected article content",
        ));
    }
    // Retain the opening Paper fields (including its bibliography behaviour)
    // for the traditional single scope containing the entire article body.
    if let [region] = p.paper.column_regions.as_slice()
        && p.paper.blocks[..region.blocks.start]
            .iter()
            .all(|b| matches!(b.kind.as_str(), "title" | "byline" | "abstract"))
        && p.paper.blocks[region.blocks.end..]
            .iter()
            .all(|b| b.kind == "bibliography")
    {
        p.paper.columns = region.columns;
        p.paper.gap_mm = region.gap_mm;
        p.paper.widths = region.widths;
        p.paper.balance = region.balance;
        p.paper.column_regions.clear();
    }
    let mut seen = HashMap::with_capacity(p.paper.blocks.len());
    let mut spans = Vec::with_capacity(p.paper.blocks.len());
    // Reserve the rich-cell runs against the document-wide node budget.
    let mut next_node = p.paper.blocks.len() + p.budget.cell_runs + 1;
    if next_node > MAX_NODES + 1 {
        return Err(ParseError::token(
            source,
            0,
            "too many nodes including table runs",
        ));
    }
    p.budget.defs = notum_math_expand::Definitions::notum();
    let mut events = p.notation.into_iter().peekable();
    for (index, (b, body)) in p.paper.blocks.iter_mut().zip(p.bodies).enumerate() {
        let start = b.span.start;
        spans.push(b.span.clone());
        while let Some((_, event)) = events.next_if(|(i, _)| *i == index) {
            event
                .apply(&mut p.budget)
                .map_err(|e| ParseError::token(source, start, e))?;
        }
        let fail = |message| ParseError::token(source, start, message);
        let line = b.line.unwrap_or(1);
        if !body.is_empty() {
            inline::lower(b, body, &p.labels, source, &mut next_node, &mut p.budget)?;
        } else if b.kind == "index-entry" {
            for run in &mut b.inlines {
                if next_node > MAX_NODES {
                    return Err(fail("too many nodes including index entries".into()));
                }
                run.id = NodeId(next_node);
                next_node += 1;
            }
        }
        if let Some(first) = seen.insert(b.id.as_str(), line) {
            return Err(fail(format!(
                "duplicate label {} first defined on line {first}",
                b.id
            )));
        }
        if !b.cites.is_empty()
            && (!p.counts.contains_key("bibliography") || p.paper.sources.is_none())
        {
            return Err(fail("citations require @sources and @bibliography".into()));
        }
        if b.kind == "bibliography" && p.paper.sources.is_none() {
            return Err(fail("@bibliography requires @sources".into()));
        }
    }
    Ok(ParsedPaper {
        paper: p.paper,
        spans,
    })
}

fn artwork(
    args: &mut Args<'_>,
    body: &str,
    high_detail: bool,
    plot: bool,
    default_theme: bool,
) -> Result<notum_model::Artwork> {
    let width = quantity(args.take("width", "100%"), "%")? / 100.;
    if width <= 0. || width > 1. {
        return Err("expected width above 0% through 100%".into());
    }
    let axes = if plot {
        let height = args.take("height", "50mm");
        let height_pt = quantity(height, "pt")?;
        if !(60.0..=900.0).contains(&height_pt) {
            return Err("plot height must be 60 to 900 pt".into());
        }
        let grid = match args.take("grid", "on") {
            "on" => true,
            "off" => false,
            _ => return Err("expected grid: on or off".into()),
        };
        let interval = |s: &str| -> Result<String> {
            if s.len() > 128 || s.contains([',', '(', ')', '@', '\n', '\r']) {
                return Err("expected a plot interval such as -2..=2".into());
            }
            notum_schema::plot_interval(s)?;
            Ok(s.into())
        };
        Some(notum_model::PlotAxes {
            domain: interval(args.take("domain", "-10..=10"))?,
            range: interval(args.take("range", "-2..=2"))?,
            grid,
            height_pt,
        })
    } else {
        None
    };
    Ok(notum_model::Artwork {
        high_detail,
        default_theme,
        width,
        body: body.into(),
        axes,
    })
}

fn label_key(value: &str) -> Result<&str> {
    let key = if value.starts_with('"') {
        quoted(value)?
    } else {
        value
    };
    if !valid_key(key)
        || key.starts_with("bib-")
        || key.starts_with("math-")
        || key.starts_with("f0-")
        || key.starts_with("f1-")
        || key.starts_with("f2-")
    {
        return Err(format!("invalid or reserved label {key}"));
    }
    Ok(key)
}
