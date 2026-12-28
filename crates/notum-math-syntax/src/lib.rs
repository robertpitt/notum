//! Notum-native display maths. This parser recognises a fixed set of operators
//! and performs no macro expansion, file access or TeX execution.
#![forbid(unsafe_code)]

mod tree;
use tree::Buffer;
pub use tree::{Element, Kind, MathEnvironment, Tree};
mod arrays;
mod diagram;
mod dimensions;
mod notation;
mod symbols;
pub use symbols::{builtin_names, is_builtin, symbol_names};

use std::fmt::Write;
use std::ops::Range;

const MAX_DEPTH: usize = 64;

/// Parse the body of one display equation into standalone Presentation MathML.
///
/// Pass the expression without its outer command braces. The caller supplies a
/// unique equation number to namespace the element IDs used by SVG layout.
///
/// # Errors
///
/// Returns a diagnostic for invalid syntax, unsupported commands or more than
/// 64 levels of nesting. A group, script or command argument adds one level
/// each, so a braced script consumes two levels.
///
/// ~~~
/// let xml = notum_math_syntax::mathml(r"\frac{x_i}{2}", 1)?;
/// assert!(xml.contains("<mfrac "));
/// # Ok::<(), String>(())
/// ~~~
pub fn mathml(body: &str, equation: usize) -> Result<String, String> {
    display_tree(body, equation).map(Tree::into_mathml)
}

/// Parse an inline expression with a unique numeric identifier. Both a decimal
/// number and its fully qualified math-inline-N spelling are accepted.
pub fn inline_mathml(body: &str, id: &str) -> Result<String, String> {
    let serial = id.strip_prefix("math-inline-").unwrap_or(id);
    inline_tree(body, serial, false).map(Tree::into_mathml)
}

pub fn display_tree(body: &str, equation: usize) -> Result<Tree, String> {
    parse_with_spans(body, &format!("math-{equation}"), "", None)
}
pub fn inline_tree(body: &str, serial: &str, cell: bool) -> Result<Tree, String> {
    if serial.is_empty() || !serial.bytes().all(|b| b.is_ascii_digit()) {
        return Err("invalid inline equation ID".into());
    }
    let prefix = if cell { "math-cell" } else { "math-inline" };
    parse_with_spans(
        body,
        &format!("{prefix}-{serial}"),
        r#" display="inline""#,
        None,
    )
}

/// Serial number (zero for the root) and UTF-8 byte range in the input.
pub type SourceSpan = (usize, Range<usize>);

/// Emit the same MathML as [mathml] plus source ranges for atoms and scripts.
/// Structural nodes without a range can inherit the union of their children.
pub fn mapped(body: &str, equation: usize) -> Result<(String, Vec<SourceSpan>), String> {
    mapped_tree(body, equation).map(|(tree, spans)| (tree.into_mathml(), spans))
}

pub fn mapped_tree(body: &str, equation: usize) -> Result<(Tree, Vec<SourceSpan>), String> {
    let mut spans = vec![(0, 0..body.len())];
    let tree = parse_with_spans(body, &format!("math-{equation}"), "", Some(&mut spans))?;
    Ok((tree, spans))
}

fn parse_with_spans(
    body: &str,
    id: &str,
    mode: &str,
    spans: Option<&mut Vec<SourceSpan>>,
) -> Result<Tree, String> {
    let mut parser = Formula {
        input: body,
        id,
        serial: 0,
        len: body.len(),
        spans,
        display: mode.is_empty(),
        tag: None,
        output: Buffer::default(),
        unnumbered: false,
        array: arrays::Spacing::default(),
    };
    // A top-level display may contain explicit row separators. Each line is
    // a single centred cell, just like a gathered environment.
    let mut multiple = false;
    loop {
        let start = parser.output.len();
        parser.row(0, Row::Group)?;
        if parser.display
            && let Some(rest) = parser.input.strip_prefix(r"\\")
        {
            parser.input = rest.trim_start();
            multiple |= !parser.input.is_empty();
        }
        if multiple {
            parser.wrap("mrow", start);
            parser.wrap("mtd", start);
            parser.wrap("mtr", start);
        }
        if !multiple || parser.input.is_empty() || parser.input.starts_with('}') {
            break;
        }
    }
    if multiple {
        parser.wrap_with("mtable", 0, r#" displaystyle="true""#);
    }
    if !parser.input.is_empty() {
        return Err("unexpected closing brace in equation".into());
    }
    if parser.unnumbered && parser.tag.is_some() {
        return Err("unnumbered display cannot have a tag".into());
    }
    Ok(parser
        .output
        .finish(id, mode, parser.tag, parser.unnumbered))
}

#[derive(Clone, Copy, PartialEq)]
enum Row {
    Group,
    Cell,
    Fenced,
    Index,
    Stack,
    InlineText,
    Quantity(char),
    Diagram,
    DiagramLabel,
    Environment,
}

struct Formula<'a, 's> {
    len: usize,
    spans: Option<&'s mut Vec<SourceSpan>>,
    input: &'a str,
    id: &'a str,
    serial: usize,
    display: bool,
    tag: Option<(String, bool)>,
    output: Buffer,
    unnumbered: bool,
    array: arrays::Spacing<'a>,
}

impl<'a> Formula<'a, '_> {
    fn mark(&mut self, start: usize) {
        if let Some(spans) = &mut self.spans {
            spans.push((self.serial, start..self.len - self.input.len()));
        }
    }

    // Keep raw Unicode in the tree. Only the MathML writer escapes it.
    fn leaf(&mut self, tag: &str, value: char) {
        let start = self.output.len();
        self.output.push(value);
        self.wrap(tag, start);
    }

    // Assign parent IDs after their children, as required by existing SVGs.
    // Only move the current subtree. MAX_DEPTH bounds nested moves.
    fn wrap(&mut self, tag: &str, start: usize) {
        self.wrap_with(tag, start, "");
    }
    fn wrap_with(&mut self, tag: &str, start: usize, attrs: &str) {
        self.serial += 1;
        self.output
            .wrap(tag, start, attrs, format!("{}-{}", self.id, self.serial));
    }

    fn peek(&mut self) -> Option<char> {
        self.input = self.input.trim_start();
        self.input.chars().next()
    }

    fn next_command(&self) -> Option<&'a str> {
        let s = self.input.strip_prefix('\\')?;
        let len = s.bytes().take_while(u8::is_ascii_alphabetic).count();
        Some(&s[..len])
    }

    fn row(&mut self, depth: usize, form: Row) -> Result<(), String> {
        if depth > MAX_DEPTH {
            return Err("equation nested too deeply".into());
        }
        let row_start = self.output.len();
        let spacing = self.array;
        let mut fraction = None;
        while !matches!(self.peek(), None | Some('}')) {
            let source_start = self.len - self.input.len();
            let command = self.next_command().unwrap_or_default();
            if (depth == 0 && self.display && self.input.starts_with(r"\\"))
                || matches!(form, Row::Quantity(right) if self.input.starts_with(right))
                || (form == Row::Environment && command == "end")
                || (form == Row::Diagram && self.diagram_boundary())
                || (form == Row::DiagramLabel && self.input.starts_with('"'))
                || (form == Row::Fenced && command == "right")
                || (form == Row::InlineText && self.input.starts_with('$'))
                || (form == Row::Index && self.input.starts_with(']'))
                || (matches!(form, Row::Cell | Row::Stack)
                    && (self.input.starts_with('&')
                        || self.input.starts_with(r"\\")
                        || matches!(command, "cr" | "end")))
            {
                break;
            }
            let start = self.output.len();
            if matches!(command, "renewcommand" | "arraycolsep") {
                self.array_spacing(command)?;
                continue;
            }
            if command == "color" || symbols::declaration(command).is_some() {
                self.input = &self.input[command.len() + 1..];
                let attrs = if command == "color" {
                    self.color()?
                } else {
                    symbols::declaration(command).unwrap()
                };
                self.row(depth + 1, form)?;
                self.wrap_with("mstyle", start, attrs);
                self.mark(source_start);
                break;
            }
            if matches!(
                command,
                "nonumber" | "notag" | "IEEEyesnumber" | "IEEEnonumber"
            ) {
                if !self.display || (depth != 0 && form != Row::Cell) {
                    return Err("number suppression requires a display".into());
                }
                // An IEEE yes-number directive restores normal display
                // numbering even after suppression earlier in this display.
                self.unnumbered = command != "IEEEyesnumber";
                self.input = &self.input[command.len() + 1..];
                continue;
            }
            if command == "tag" {
                if depth != 0 || !self.display || self.tag.is_some() {
                    return Err("a single tag is allowed at display level".into());
                }
                self.input = &self.input[4..];
                let star = self.input.starts_with('*');
                if star {
                    self.input = &self.input[1..];
                }
                self.tag = Some((notation::display_tag(self.literal("tag")?)?, star));
                continue;
            }
            if matches!(command, "over" | "atop" | "choose") {
                if fraction.is_some() || start == row_start {
                    return Err("expected a single infix fraction with a numerator".into());
                }
                self.input = &self.input[command.len() + 1..];
                self.wrap("mrow", row_start);
                fraction = Some((self.output.len(), command));
                continue;
            }
            let mut limits = symbols::limits(command).is_some()
                || notation::extrema(command).is_some()
                || matches!(
                    command,
                    "mathop" | "sideset" | "underbrace" | "overbrace" | "dsum" | "dprod"
                )
                || self.input.starts_with(r"\operatorname*");
            if matches!(self.input.as_bytes().first(), Some(b'^' | b'_' | b'\'')) {
                // TeX attaches an initial script to an empty base.
                self.empty_base();
            } else if let Some(after) = self.input.strip_prefix("{}") {
                self.input = after;
                self.empty_base();
            } else if matches!(form, Row::Quantity(_)) && self.input.starts_with(['(', '[']) {
                self.quantity(depth)?;
                self.mark(source_start);
            } else {
                self.atom(depth)?;
            }
            self.peek();
            if let Some(modifier @ ("limits" | "nolimits" | "displaylimits")) = self.next_command()
            {
                if !limits
                    && !matches!(
                        command,
                        "int"
                            | "tsum"
                            | "tprod"
                            | "iint"
                            | "iiint"
                            | "iiiint"
                            | "oint"
                            | "ooint"
                            | "oiiint"
                            | "operatorname"
                            | "det"
                            | "gcd"
                            | "Pr"
                    )
                {
                    return Err(format!("\\{modifier} requires an operator"));
                }
                self.input = &self.input[modifier.len() + 1..];
                limits = modifier != "nolimits";
                if modifier == "limits" {
                    self.output.force_limits(start);
                }
            }
            let scripts = self.output.len();
            let (mut lower, mut upper) = (false, false);
            while let Some(marker @ ('_' | '^' | '\'' | '₀'..='₉')) = self.peek() {
                let digits = matches!(marker, '₀'..='₉');
                let c = if digits { '_' } else { marker };
                if !digits {
                    self.input = &self.input[1..];
                }
                let slot = if c == '_' { &mut lower } else { &mut upper };
                if *slot {
                    return Err(format!("duplicate {c} script"));
                }
                *slot = true;
                if c == '\'' {
                    let primes_start = self.output.len();
                    self.output.push('′');
                    while let Some(rest) = self.input.strip_prefix('\'') {
                        self.output.push('′');
                        self.input = rest;
                    }
                    self.wrap("mo", primes_start);
                    if self.peek() == Some('^') {
                        self.input = &self.input[1..];
                        self.script(depth)?;
                        self.wrap("mrow", primes_start);
                    }
                    continue;
                }
                // MathML puts lower scripts first even when the source says x^2_i.
                let saved = (c == '_' && upper).then(|| self.output.split_off(scripts));
                if digits {
                    let from = self.len - self.input.len();
                    let at = self.output.len();
                    while let Some(d @ '₀'..='₉') = self.input.chars().next() {
                        self.output
                            .push((b'0' + (d as u32 - '₀' as u32) as u8) as char);
                        self.input = &self.input[d.len_utf8()..];
                    }
                    self.wrap("mn", at);
                    self.mark(from);
                } else {
                    self.script(depth)?;
                }
                if let Some(superscript) = saved {
                    self.output.extend(superscript);
                }
            }
            let tag = match (lower, upper) {
                (true, true) if limits => "munderover",
                (true, true) => "msubsup",
                (true, false) if limits => "munder",
                (true, false) => "msub",
                (false, true) if limits => "mover",
                (false, true) => "msup",
                (false, false) => continue,
            };
            self.wrap(tag, start);
            self.mark(source_start);
        }
        self.array = spacing;
        if self.output.len() == row_start {
            return Err("expected a nonempty maths expression".into());
        }
        if let Some((denominator, command)) = fraction {
            if denominator == self.output.len() {
                return Err("missing denominator".into());
            }
            self.wrap("mrow", denominator);
            if command == "choose" {
                self.wrap_with("mfrac", row_start, r#" linethickness="0""#);
                let fraction = self.output.split_off(row_start);
                self.fence('(');
                self.output.extend(fraction);
                self.fence(')');
                self.wrap("mrow", row_start);
            } else if command == "atop" {
                self.wrap_with("mfrac", row_start, r#" linethickness="0""#);
            } else {
                self.wrap("mfrac", row_start);
            }
        }
        Ok(())
    }

    fn script(&mut self, depth: usize) -> Result<(), String> {
        self.peek();
        if let Some(rest) = self.input.strip_prefix("{}") {
            self.input = rest;
            self.empty_base();
            Ok(())
        } else {
            self.atom(depth + 1)
        }
    }

    fn empty_base(&mut self) {
        self.wrap_with("mspace", self.output.len(), r#" width="0em""#);
    }

    fn literal(&mut self, name: &str) -> Result<&'a str, String> {
        let (value, rest) = self
            .input
            .trim_start()
            .strip_prefix('{')
            .and_then(|s| s.split_once('}'))
            .ok_or_else(|| format!("expected a braced argument for \\{name}"))?;
        self.input = rest;
        Ok(value)
    }

    fn index(&mut self, depth: usize) -> Result<bool, String> {
        if self.peek() != Some('[') {
            return Ok(false);
        }
        self.input = &self.input[1..];
        let at = self.output.len();
        self.row(depth + 1, Row::Index)?;
        self.input = self
            .input
            .strip_prefix(']')
            .ok_or("missing closing bracket in math index")?;
        self.wrap("mrow", at);
        Ok(true)
    }

    fn group(&mut self, depth: usize) -> Result<(), String> {
        if self.peek() != Some('{') {
            return Err("expected a braced maths argument".into());
        }
        self.atom(depth + 1)
    }

    fn fence(&mut self, ch: char) {
        let start = self.output.len();
        self.output.push(ch);
        self.wrap_with("mo", start, r#" fence="true" stretchy="true""#);
    }

    // A dot marks the invisible half of a one-sided delimiter pair.
    fn delimiter(&mut self, size: Option<&str>) -> Result<(), String> {
        let ch = match self.peek() {
            Some(ch @ ('<' | '>')) => {
                self.input = &self.input[1..];
                if ch == '<' { '⟨' } else { '⟩' }
            }
            Some(ch @ ('(' | ')' | '[' | ']' | '|' | '.')) => {
                self.input = &self.input[1..];
                ch
            }
            Some('\\') => {
                self.input = &self.input[1..];
                let name = self.command()?;
                match name {
                    "{" | "lbrace" => '{',
                    "}" | "rbrace" => '}',
                    "llbracket" => '⟦',
                    "rrbracket" => '⟧',
                    "llangle" => '⟪',
                    "rrangle" => '⟫',
                    "lbrack" => '[',
                    "rbrack" => ']',
                    "langle" => '⟨',
                    "rangle" => '⟩',
                    "vert" | "lvert" | "rvert" => '|',
                    "|" | "Vert" | "lVert" | "rVert" => '‖',
                    "lfloor" => '⌊',
                    "rfloor" => '⌋',
                    "lceil" => '⌈',
                    "rceil" => '⌉',
                    _ => return Err(format!("invalid delimiter \\{name}")),
                }
            }
            _ => return Err("expected a delimiter".into()),
        };
        if let Some(size) = size {
            if ch == '.' {
                return Err("invisible delimiter requires left or right".into());
            }
            let start = self.output.len();
            self.output.push(ch);
            self.wrap_with(
                "mo",
                start,
                &format!(r#" stretchy="true" minsize="{size}em" maxsize="{size}em""#),
            );
        } else if ch != '.' {
            self.fence(ch);
        }
        Ok(())
    }

    fn command(&mut self) -> Result<&'a str, String> {
        let mut len = self
            .input
            .bytes()
            .take_while(u8::is_ascii_alphabetic)
            .count();
        if len == 0 {
            len = self
                .input
                .chars()
                .next()
                .ok_or("expected a maths command after backslash")?
                .len_utf8();
        }
        let (name, rest) = self.input.split_at(len);
        self.input = rest;
        Ok(name)
    }

    fn variant(&mut self, name: &str, depth: usize) -> Result<(), String> {
        let variant = match name {
            "mathrm" => "normal",
            "mathbf" => "bold",
            "mathbfcal" | "mathbfscr" => "bold-script",
            "pmb" | "bm" | "boldsymbol" => "bold-italic",
            "mathit" => "italic",
            "mathbb" | "mathbbm" | "mathds" => "double-struck",
            "mathfrak" => "fraktur",
            "mathcal" | "mathscr" => "script",
            "mathsf" => "sans-serif",
            "mathtt" => "monospace",
            _ => unreachable!(),
        };
        let braced = self.peek() == Some('{');
        let original = self.input;
        if braced {
            self.input = &self.input[1..];
        }
        let start = self.output.len();
        loop {
            let c = self
                .peek()
                .ok_or_else(|| format!("expected identifier in \\{name}"))?;
            self.input = &self.input[c.len_utf8()..];
            if c == '}' && braced {
                break;
            }
            let identifier = match c {
                '\\' => symbols::identifier(self.command()?),
                c if c.is_ascii_alphanumeric()
                    || ('Α'..='ω').contains(&c)
                    || name == "mathrm" && c == '.' =>
                {
                    Some(c)
                }
                _ => None,
            };
            if let Some(ch) = identifier {
                self.output.push(ch);
            } else {
                if name == "mathrm" && c == '&' {
                    return Err("unexpected & in roman identifier".into());
                }
                // Multi-token expressions preserve scripts, grouping and nested
                // font switches by applying the variant at the style boundary.
                self.input = original;
                self.output.truncate(start);
                self.atom(depth + 1)?;
                self.wrap_with("mstyle", start, &format!(r#" mathvariant="{variant}""#));
                return Ok(());
            }
            if !braced {
                break;
            }
        }
        if self.output.len() == start {
            return Err(format!("empty \\{name} identifier"));
        }
        self.wrap_with("mi", start, &format!(r#" mathvariant="{variant}""#));
        Ok(())
    }

    /// Parse one side of an AMS operator. Each side holds at most one
    /// lower and one upper script, in either order.
    fn side_scripts(&mut self, depth: usize) -> Result<[Option<Vec<Element>>; 2], String> {
        if self.peek() != Some('{') {
            return Err("expected braced side scripts".into());
        }
        self.input = &self.input[1..];
        let mut sides = [None, None];
        while let Some(c @ ('_' | '^' | '\'')) = self.peek() {
            self.input = &self.input[1..];
            let slot = &mut sides[usize::from(c != '_')];
            if slot.is_some() {
                return Err("duplicate side script".into());
            }
            let at = self.output.len();
            if c == '\'' {
                self.leaf("mo", '′');
            } else {
                self.script(depth)?;
            }
            *slot = Some(self.output.split_off(at));
        }
        self.input = self
            .input
            .strip_prefix('}')
            .ok_or("expected a subscript or superscript inside sideset")?;
        Ok(sides)
    }

    fn sideset(&mut self, depth: usize) -> Result<(), String> {
        let start = self.output.len();
        let left = self.side_scripts(depth)?;
        let [sub, sup] = self.side_scripts(depth)?;
        self.atom(depth + 1)?;
        if left.iter().any(Option::is_some) {
            self.wrap("mprescripts", self.output.len());
            for script in left {
                if let Some(script) = script {
                    self.output.extend(script);
                } else {
                    self.empty_base();
                }
            }
            self.wrap("mmultiscripts", start);
        }
        let tag = match (sub.is_some(), sup.is_some()) {
            (false, false) => return Ok(()),
            (true, true) => "msubsup",
            (false, true) => "msup",
            (true, false) => "msub",
        };
        for script in [sub, sup].into_iter().flatten() {
            self.output.extend(script);
        }
        self.wrap(tag, start);
        Ok(())
    }

    fn matrix(&mut self, depth: usize) -> Result<(), String> {
        let (env, rest) = self
            .input
            .strip_prefix('{')
            .and_then(|s| s.split_once('}'))
            .ok_or("expected a maths environment name")?;
        self.input = rest;
        let start = self.output.len();
        if env == "scriptsize" {
            self.row(depth + 1, Row::Environment)?;
            self.input = self
                .input
                .strip_prefix(r"\end{scriptsize}")
                .ok_or("expected end of scriptsize")?;
            self.wrap_with(
                "mstyle",
                start,
                symbols::declaration("scriptstyle").unwrap(),
            );
            return Ok(());
        }
        if matches!(env, "tikzcd" | "diagram") {
            return self.diagram(depth, env == "diagram");
        }
        let pairs = if matches!(env, "alignedat" | "alignat" | "alignat*") {
            Some(
                self.literal(env)?
                    .trim()
                    .parse::<usize>()
                    .ok()
                    .filter(|n| (1..=64).contains(n))
                    .ok_or("alignat requires 1 to 64 column pairs")?,
            )
        } else {
            None
        };
        let alignment = if env == "array" {
            Some(arrays::Columns::parse(&self.array_preamble()?)?)
        } else {
            None
        };
        let fences = match env {
            "matrix" | "smallmatrix" | "alignedat" | "alignat" | "alignat*" | "aligned"
            | "array" | "split" | "align" | "align*" | "gather" | "gather*" | "gathered"
            | "multline" | "multline*" | "multlined" | "eqnarray" | "eqnarray*" => None,
            "Vmatrix" => Some(('‖', '‖')),
            "Bmatrix" => Some(('{', '}')),
            "pmatrix" => Some(('(', ')')),
            "bmatrix" => Some(('[', ']')),
            "vmatrix" => Some(('|', '|')),
            "cases" | "dcases" => {
                self.fence('{');
                None
            }
            _ => return Err(format!("unsupported maths environment {env}")),
        };
        let end = format!(r"\end{{{env}}}");
        if let Some((open, _)) = fences {
            self.fence(open);
        }
        let table = self.output.len();
        let mut columns = None;
        let mut rowlines = Vec::new();
        let top_rule = if env == "array" { self.row_rules()? } else { 0 };
        if top_rule > 0 && self.input.starts_with(&end) {
            return Err("row rule requires a following row".into());
        }
        let mut bottom_rule = 0;
        let mut gaps = Vec::new();
        let mut implicit = 0usize;
        let cases = matches!(env, "cases" | "dcases");
        let default_gap = if cases { "0.24em" } else { "0em" };
        loop {
            let row = self.output.len();
            let mut count = 0;
            loop {
                let cell = self.output.len();
                self.peek();
                if count == 0
                    && let Some(cols) = &alignment
                    && self.next_command() == Some("multicolumn")
                {
                    self.spanning_heading(cols, depth)?;
                    self.peek();
                    count = cols.align.len();
                    break;
                }
                if self.input.starts_with('&')
                    || matches!(
                        env,
                        "cases"
                            | "dcases"
                            | "align"
                            | "align*"
                            | "alignedat"
                            | "alignat"
                            | "alignat*"
                            | "aligned"
                            | "split"
                            | "array"
                            | "eqnarray"
                            | "eqnarray*"
                    ) && (self.input.starts_with(r"\\")
                        || self.next_command() == Some("cr")
                        || self.input.starts_with(&end))
                {
                    self.wrap_with("mspace", cell, r#" width="0em""#);
                } else {
                    self.row(depth + 1, Row::Cell)?;
                }
                self.wrap("mrow", cell);
                self.wrap("mtd", cell);
                count += 1;
                if let Some(rest) = self.input.strip_prefix('&') {
                    self.input = rest;
                } else {
                    break;
                }
            }
            if let Some(cols) = alignment
                .as_ref()
                .map(|c| c.align.len())
                .or_else(|| pairs.map(|p| p * 2))
            {
                if count > cols {
                    return Err("array has more cells than declared columns".into());
                }
                // An array may end a row early. Keep a rectangular MathML grid
                // without allowing a tiny input to induce quadratic expansion.
                implicit += cols - count;
                if implicit > 1024 {
                    return Err("too many implicit array cells".into());
                }
                while count < cols {
                    let at = self.output.len();
                    self.empty_base();
                    self.wrap("mrow", at);
                    self.wrap("mtd", at);
                    count += 1;
                }
            }
            if matches!(env, "gather" | "gather*" | "gathered") && count != 1 {
                return Err("gather expects one column".into());
            }
            if matches!(env, "multline" | "multline*" | "multlined") && count != 1 {
                return Err("multline expects one column".into());
            }
            if matches!(env, "eqnarray" | "eqnarray*") && count != 3 {
                return Err("eqnarray expects three columns".into());
            }
            if env == "split" && count > 2 {
                return Err("split takes one alignment marker per row".into());
            }
            if matches!(env, "cases" | "dcases") && count == 1 {
                let at = self.output.len();
                self.empty_base();
                self.wrap("mrow", at);
                self.wrap("mtd", at);
                count = 2;
            }
            if matches!(env, "cases" | "dcases") && count != 2 {
                return Err("each cases row needs two columns".into());
            }
            if *columns.get_or_insert(count) != count {
                return Err("unequal maths row lengths".into());
            }
            self.wrap("mtr", row);
            if let Some(rest) = self.input.strip_prefix(&end) {
                self.input = rest;
                break;
            }
            self.input = if self.next_command() == Some("cr") {
                &self.input[3..]
            } else {
                self.input
                    .strip_prefix(r"\\")
                    .ok_or_else(|| format!("expected {end} or a row separator"))?
            };
            self.peek();
            let gap = if let Some(rest) = self.input.strip_prefix('[') {
                let (raw, tail) = rest.split_once(']').ok_or("unterminated row spacing")?;
                self.input = tail.trim_start();
                Some(dimensions::length(raw)?)
            } else {
                None
            };
            if let Some(rest) = self.input.strip_prefix(&end) {
                if gap.is_some() {
                    return Err("row gap requires a following row".into());
                }
                self.input = rest;
                break;
            }
            let lines = self.row_rules()?;
            if self.input.starts_with(&end) {
                if env != "array" || gap.is_some() {
                    return Err("row rule requires a following row".into());
                }
                self.input = &self.input[end.len()..];
                bottom_rule = lines;
                break;
            }
            gaps.push(gap.unwrap_or_else(|| default_gap.into()));
            rowlines.push(lines);
        }
        // MathML repeats only the last column setting. Spell out alternating
        // left/right pairs and their gaps for systems with several relations.
        let mut attrs = match env {
            "array" => {
                let mut attrs = alignment.unwrap().attributes(top_rule, bottom_rule);
                self.array.attributes(&mut attrs)?;
                attrs
            }
            "eqnarray" | "eqnarray*" => r#" columnalign="right center left""#.to_owned(),
            "alignedat" | "alignat" | "alignat*" | "aligned" | "align" | "align*" | "split" => {
                let count = columns.unwrap();
                let align = ["right", "left"]
                    .into_iter()
                    .cycle()
                    .take(count)
                    .collect::<Vec<_>>()
                    .join(" ");
                let gaps = ["0em", if pairs.is_some() { "0em" } else { "2em" }]
                    .into_iter()
                    .cycle()
                    .take(count - 1)
                    .collect::<Vec<_>>()
                    .join(" ");
                if gaps.is_empty() {
                    r#" columnalign="right""#.to_owned()
                } else {
                    format!(r#" columnalign="{align}" columnspacing="{gaps}""#)
                }
            }
            "cases" | "dcases" => r#" columnalign="left""#.to_owned(),
            _ => String::new(),
        };
        if env == "dcases" {
            attrs.push_str(r#" displaystyle="true""#);
        }
        arrays::line_attributes(&mut attrs, "row", &rowlines);
        if gaps.iter().any(|g| g != default_gap) {
            write!(attrs, r#" rowspacing="{}""#, gaps.join(" ")).unwrap();
        } else if cases {
            write!(attrs, r#" rowspacing="{default_gap}""#).unwrap();
        }
        self.wrap_with("mtable", table, &attrs);
        let hint = match env {
            "gather" | "gather*" | "gathered" => Some(MathEnvironment::Gathered),
            "multline" | "multline*" | "multlined" => Some(MathEnvironment::Multlined),
            "split" => Some(MathEnvironment::Split),
            "smallmatrix" => Some(MathEnvironment::SmallMatrix),
            _ => pairs.map(|p| MathEnvironment::AlignedAt(p as u8)),
        };
        if let Some(hint) = hint {
            self.output.mark_table(table, hint);
        }
        if let Some((_, close)) = fences {
            self.fence(close);
        }
        if fences.is_some() || matches!(env, "cases" | "dcases") {
            self.wrap("mrow", start);
        }
        if env == "smallmatrix" {
            self.wrap_with(
                "mstyle",
                start,
                symbols::declaration("scriptstyle").unwrap(),
            );
        }
        Ok(())
    }

    /// Parse literal prose, allowing escaped punctuation and paired inline
    /// maths. Never interpret unrecognised control words as literal markup.
    fn text_argument(&mut self, name: &str, depth: usize) -> Result<(), String> {
        if depth > MAX_DEPTH {
            return Err("equation nested too deeply".into());
        }
        let start = self.output.len();
        let variant = match name {
            "textbf" => r#" mathvariant="bold""#,
            "textit" | "emph" => r#" mathvariant="italic""#,
            "textsf" => r#" mathvariant="sans-serif""#,
            "texttt" => r#" mathvariant="monospace""#,
            "textsc" => r#" data-small-caps="true""#,
            _ => "",
        };
        if let Some(ch) = self.peek()
            && name != "operatorname"
            && ch.is_alphanumeric()
        {
            self.input = &self.input[ch.len_utf8()..];
            self.output.push(ch);
            self.wrap_with("mtext", start, variant);
            return Ok(());
        }
        self.input = self
            .input
            .strip_prefix('{')
            .ok_or_else(|| format!("expected a braced argument for \\{name}"))?;
        if name == "operatorname"
            && let Some(
                style @ ("mathbb" | "mathbbm" | "mathds" | "mathbf" | "mathrm" | "mathsf"
                | "mathit" | "mathtt" | "mathcal" | "mathfrak" | "mathscr"),
            ) = self.next_command()
        {
            self.input = &self.input[style.len() + 1..];
            self.variant(style, depth + 1)?;
            self.input = self
                .input
                .trim_start()
                .strip_prefix('}')
                .ok_or("expected a single styled operator name")?;
            return self.output.style_operator(start);
        }
        if (name == "mbox" || (name == "text" && start > 0)) && self.input.starts_with('}') {
            self.input = &self.input[1..];
            self.empty_base();
            return Ok(());
        }
        self.text_line(name, depth, variant).map(|_| ())
    }

    fn paragraph_box(&mut self, depth: usize) -> Result<(), String> {
        let width = dimensions::length(self.literal("parbox")?)?;
        if width.starts_with('-') || matches!(width.as_str(), "0pt" | "0em" | "0ex") {
            return Err("expected a positive paragraph width".into());
        }
        self.input = self
            .input
            .trim_start()
            .strip_prefix('{')
            .ok_or("expected a braced paragraph")?
            .trim_start();
        let size = match self.next_command() {
            Some(size @ ("tiny" | "scriptsize" | "small")) => {
                self.input = self.input[1 + size.len()..].trim_start();
                match size {
                    "tiny" => "50%",
                    "scriptsize" => "70%",
                    _ => "90%",
                }
            }
            _ => "100%",
        };
        let start = self.output.len();
        loop {
            let line = self.output.len();
            let more = self.text_line("parbox", depth, "")?;
            self.wrap("mtd", line);
            self.wrap("mtr", line);
            if !more {
                break;
            }
        }
        self.wrap_with(
            "mtable",
            start,
            &format!(r#" columnalign="left" width="{width}" data-parbox="true""#),
        );
        self.wrap_with(
            "mstyle",
            start,
            &format!(r#" scriptlevel="0" mathsize="{size}""#),
        );
        Ok(())
    }

    /// Parse through the closing brace or an explicit paragraph break.
    /// Keep paragraph words separate so the line breaker can wrap them.
    fn text_line(&mut self, name: &str, depth: usize, variant: &str) -> Result<bool, String> {
        let start = self.output.len();
        let paragraph = name == "parbox";
        let mut token = start;
        let mut text_style = None;
        let mut space = false;
        let mut mixed = false;
        while let Some(mut ch) = self.input.chars().next() {
            let before_escape = self.input;
            self.input = &self.input[ch.len_utf8()..];
            let row_break = paragraph && ch == '\\' && self.input.starts_with('\\');
            if ch == '}' || row_break {
                if self.output.len() == start
                    || ((name == "operatorname" || paragraph) && self.output.blank(start))
                {
                    return Err(format!("expected nonempty plain text in \\{name}"));
                }
                if name == "operatorname" {
                    self.function(start);
                } else if self.output.blank(start) {
                    self.output.truncate(start);
                    self.wrap_with("mspace", start, r#" width="0.333333em""#);
                } else {
                    if token < self.output.len() {
                        self.wrap_with("mtext", token, variant);
                    }
                    if mixed || paragraph {
                        self.wrap("mrow", start);
                    }
                    if let Some(attrs) = text_style {
                        self.wrap_with("mstyle", start, attrs);
                    }
                }
                if row_break {
                    self.input = self.input[1..].trim_start();
                }
                return Ok(row_break);
            }
            if ch == '$' && name != "operatorname" {
                if token < self.output.len() {
                    self.wrap_with("mtext", token, variant);
                }
                let at = self.output.len();
                self.row(depth + 1, Row::InlineText)?;
                self.input = self
                    .input
                    .strip_prefix('$')
                    .ok_or("missing closing dollar sign inside text")?;
                self.wrap_with("mstyle", at, r#" displaystyle="false""#);
                mixed = true;
                token = self.output.len();
                space = false;
                continue;
            }
            if ch == '\\' {
                let escape = self.command()?;
                if name == "operatorname" && escape == "," {
                    self.output.push('\u{2009}');
                    space = false;
                    continue;
                }
                if escape == "/"
                    && matches!(name, "textit" | "emph")
                    && self.input.starts_with('}')
                    && !self.output.blank(token)
                {
                    self.wrap_with(
                        "mtext",
                        token,
                        r#" mathvariant="italic" data-italic-correction="true""#,
                    );
                    token = self.output.len();
                    continue;
                }
                if name != "operatorname" {
                    if token == start
                        && self.output.len() == start
                        && matches!(escape, "tiny" | "scriptsize" | "bf" | "it" | "color")
                    {
                        text_style = if escape == "color" {
                            Some(self.color()?)
                        } else {
                            symbols::declaration(escape)
                        };
                        self.input = self.input.trim_start();
                        if self.input.starts_with('{') {
                            self.text_argument(name, depth + 1)?;
                            token = self.output.len();
                            mixed = true;
                        }
                        continue;
                    }
                    if matches!(
                        escape,
                        "textbf"
                            | "textit"
                            | "textup"
                            | "textrm"
                            | "textsf"
                            | "texttt"
                            | "textnormal"
                            | "emph"
                            | "textsc"
                            | "textcolor"
                            | "ensuremath"
                            | "hspace"
                            | "enspace"
                            | "begin"
                            | ","
                            | ";"
                            | "!"
                            | ":"
                            | "quad"
                            | "qquad"
                            | "thinspace"
                    ) {
                        if token < self.output.len() {
                            self.wrap_with("mtext", token, variant);
                        }
                        // Reuse the normal command handlers with their depth check.
                        if escape == "textcolor" {
                            let attrs = self.color()?;
                            let at = self.output.len();
                            self.text_argument("text", depth + 1)?;
                            self.wrap_with("mstyle", at, attrs);
                        } else {
                            self.input = before_escape;
                            self.atom(depth + 1)?;
                        }
                        mixed = true;
                        token = self.output.len();
                        space = false;
                        continue;
                    }
                }
                ch = match escape {
                    "textendash" | "textemdash" => {
                        self.input = self.input.trim_start();
                        if escape == "textendash" { '–' } else { '—' }
                    }
                    "{" | "}" | "#" | "&" | "$" | "_" | "%" | " " => escape.chars().next().unwrap(),
                    _ => return Err(format!("unsupported text escape \\{escape}")),
                };
            } else if matches!(ch, '{' | '$' | '\u{fffe}' | '\u{ffff}')
                || ch.is_control() && !ch.is_whitespace()
            {
                return Err(format!("expected plain text in \\{name}"));
            }
            if ch.is_whitespace() {
                if !space {
                    self.output.push(' ');
                    if paragraph {
                        self.wrap_with("mtext", token, variant);
                        token = self.output.len();
                    }
                }
                space = true;
                continue;
            }
            space = false;
            self.output.push(ch);
        }
        Err(format!("missing closing brace in \\{name}"))
    }

    fn function(&mut self, start: usize) {
        self.wrap_with(
            "mo",
            start,
            r#" form="prefix" lspace="0em" rspace="0.166667em""#,
        );
    }

    fn atom(&mut self, depth: usize) -> Result<(), String> {
        self.peek();
        let start = self.len - self.input.len();
        self.read_atom(depth)?;
        self.mark(start);
        Ok(())
    }

    fn read_atom(&mut self, depth: usize) -> Result<(), String> {
        if depth > MAX_DEPTH {
            return Err("equation nested too deeply".into());
        }
        let start = self.output.len();
        let c = self.peek().ok_or("expected a maths argument")?;
        self.input = &self.input[c.len_utf8()..];
        match c {
            '{' => {
                // Scoped legacy declarations are safe for simple identifiers.
                // Never let a switch silently change the rest of the equation.
                for (prefix, variant) in [(r"\rm", "normal"), (r"\bf", "bold"), (r"\cal", "script")]
                {
                    if let Some(rest) = self.input.trim_start().strip_prefix(prefix)
                        && rest.starts_with(char::is_whitespace)
                        && let Some((value, tail)) = rest.split_once('}')
                        && !value.trim().is_empty()
                        && value.trim().chars().all(|c| c.is_ascii_alphanumeric())
                    {
                        self.input = tail;
                        self.output.push_str(value.trim());
                        self.wrap_with("mi", start, &format!(r#" mathvariant="{variant}""#));
                        return Ok(());
                    }
                }
                self.row(depth + 1, Row::Group)?;
                self.input = self
                    .input
                    .strip_prefix('}')
                    .ok_or("missing closing brace in equation")?;
                self.wrap("mrow", start);
            }
            '\\' => {
                let name = match self.command()? {
                    "Vec" => "vec",
                    "Tilde" => "tilde",
                    "Hat" => "hat",
                    "Bar" => "bar",
                    "Dot" => "dot",
                    "Ddot" => "ddot",
                    "Check" => "check",
                    "Breve" => "breve",
                    other => other,
                };
                match name {
                    "," | ";" | "!" | ":" | " " | ">" | "quad" | "qquad" | "thinspace"
                    | "medspace" | "thickspace" | "negthinspace" | "enspace" => {
                        let space = match name {
                            "enspace" => "0.5",
                            "quad" => "1",
                            "qquad" => "2",
                            "!" | "negthinspace" => "-0.166667",
                            ";" | "thickspace" => "0.277778",
                            ":" | ">" | "medspace" => "0.222222",
                            " " => "0.333333",
                            _ => "0.166667",
                        };
                        self.wrap_with("mspace", start, &format!(r#" width="{space}em""#));
                    }
                    "{" | "}" | "%" | "#" | "$" | "_" | "&" => {
                        self.leaf("mo", name.as_bytes()[0] as char)
                    }
                    "|" => self.leaf("mo", '‖'),
                    "big" | "bigl" | "bigr" => self.delimiter(Some("1.2"))?,
                    "Big" | "Bigl" | "Bigr" => self.delimiter(Some("1.8"))?,
                    "bigg" | "biggl" | "biggr" => self.delimiter(Some("2.4"))?,
                    "Bigg" | "Biggl" | "Biggr" => self.delimiter(Some("3"))?,
                    "mathrm" | "mathbf" | "mathbb" | "mathbbm" | "mathds" | "mathcal"
                    | "mathscr" | "mathit" | "mathtt" | "mathsf" | "mathfrak" | "pmb"
                    | "mathbfcal" | "mathbfscr" | "bm" | "boldsymbol" => {
                        self.variant(name, depth)?
                    }
                    "acute" | "grave" | "hat" | "widehat" | "tilde" | "widetilde" | "vec"
                    | "bar" | "overline" | "dot" | "ddot" | "breve" | "check" | "mathring"
                    | "overrightarrow" | "overleftarrow" | "overleftrightarrow" | "dddot" => {
                        self.atom(depth + 1)?;
                        let accent = self.output.len();
                        self.output.push(match name {
                            "acute" => '´',
                            "grave" => '`',
                            "hat" | "widehat" => 'ˆ',
                            "tilde" | "widetilde" => '˜',
                            "vec" => '⃗',
                            "overleftarrow" => '←',
                            "overleftrightarrow" => '↔',
                            "dddot" => '⃛',
                            "overrightarrow" => '→',
                            "overline" => '‾',
                            "bar" => '¯',
                            "dot" => '˙',
                            "ddot" => '¨',
                            "breve" => '˘',
                            "mathring" => '˚',
                            _ => 'ˇ',
                        });
                        let wide = matches!(
                            name,
                            "widehat"
                                | "widetilde"
                                | "overline"
                                | "overrightarrow"
                                | "overleftarrow"
                                | "overleftrightarrow"
                        );
                        self.wrap_with(
                            "mo",
                            accent,
                            if wide {
                                r#" stretchy="true""#
                            } else {
                                r#" stretchy="false""#
                            },
                        );
                        self.wrap_with("mover", start, r#" accent="true""#);
                    }
                    "underline" | "utilde" => {
                        self.atom(depth + 1)?;
                        let line = self.output.len();
                        self.output.push(if name == "utilde" { '˜' } else { '_' });
                        self.wrap_with("mo", line, r#" stretchy="true""#);
                        self.wrap_with("munder", start, r#" accentunder="true""#);
                    }
                    "bra" | "ket" | "braket" => {
                        self.fence(if name == "ket" { '|' } else { '⟨' });
                        self.group(depth)?;
                        self.fence(if name == "bra" { '|' } else { '⟩' });
                        self.wrap("mrow", start);
                    }
                    "begin" => self.matrix(depth)?,
                    "left" => {
                        self.delimiter(None)?;
                        self.peek();
                        if self.next_command() == Some("right") {
                            self.empty_base();
                        } else {
                            self.row(depth + 1, Row::Fenced)?;
                        }
                        self.input = self
                            .input
                            .strip_prefix(r"\right")
                            .ok_or(r"missing \right delimiter")?;
                        self.delimiter(None)?;
                        self.wrap("mrow", start);
                    }
                    "overset" | "underset" | "stackrel" => {
                        self.script(depth)?;
                        let label = self.output.split_off(start);
                        self.atom(depth + 1)?;
                        self.output.extend(label);
                        self.wrap(
                            if name == "underset" {
                                "munder"
                            } else {
                                "mover"
                            },
                            start,
                        );
                    }
                    "overbrace" | "underbrace" => {
                        self.atom(depth + 1)?;
                        let mark = self.output.len();
                        let over = name == "overbrace";
                        self.output.push(if over { '⏞' } else { '⏟' });
                        self.wrap_with("mo", mark, r#" stretchy="true""#);
                        if over {
                            self.wrap_with("mover", start, r#" accent="true""#);
                        } else {
                            self.wrap_with("munder", start, r#" accentunder="true""#);
                        }
                    }
                    "boxed" => {
                        self.group(depth)?;
                        self.wrap_with("menclose", start, r#" notation="box""#);
                    }
                    "sideset" => self.sideset(depth)?,
                    "prescript" => {
                        self.script(depth)?;
                        let upper = self.output.split_off(start);
                        self.script(depth)?;
                        let lower = self.output.split_off(start);
                        self.atom(depth + 1)?;
                        self.wrap("mprescripts", self.output.len());
                        self.output.extend(lower);
                        self.output.extend(upper);
                        self.wrap("mmultiscripts", start);
                    }
                    "substack" => {
                        if self.peek() != Some('{') {
                            return Err("expected a braced stack".into());
                        }
                        self.input = &self.input[1..];
                        loop {
                            let at = self.output.len();
                            self.row(depth + 1, Row::Stack)?;
                            self.wrap("mrow", at);
                            self.wrap("mtd", at);
                            self.wrap("mtr", at);
                            if let Some(rest) = self.input.strip_prefix('}') {
                                self.input = rest;
                                break;
                            }
                            self.input = self
                                .input
                                .strip_prefix(r"\\")
                                .ok_or("expected a stack row separator or closing brace")?;
                        }
                        self.wrap_with("mtable", start, r#" columnalign="center""#);
                    }
                    "xrightarrow" | "xleftarrow" => {
                        self.output
                            .push(if name == "xrightarrow" { '→' } else { '←' });
                        self.wrap_with("mo", start, r#" stretchy="true""#);
                        let lower = self.index(depth)?;
                        if self.peek() != Some('{') {
                            return Err("expected a braced arrow annotation".into());
                        }
                        self.script(depth)?;
                        self.wrap(if lower { "munderover" } else { "mover" }, start);
                    }
                    "middle" => self.delimiter(None)?,
                    "rule" => self.strut()?,
                    "not" => {
                        let relation = self.peek().ok_or("expected relation after not")?;
                        self.input = &self.input[relation.len_utf8()..];
                        let symbol = if relation == '\\' {
                            symbols::operator(self.command()?)
                                .ok_or("expected relation after not")?
                        } else {
                            relation
                        };
                        self.leaf(
                            "mo",
                            symbols::negated(symbol).ok_or("unsupported negated relation")?,
                        );
                    }
                    "mathop" => {
                        self.script(depth)?;
                        self.wrap("mrow", start);
                    }
                    "mathrel" | "mathord" | "mathbin" => {
                        self.atom(depth + 1)?;
                        let class = match name {
                            "mathord" => r#" data-tex-class="ord""#,
                            "mathbin" => r#" data-tex-class="bin""#,
                            _ => r#" data-tex-class="rel""#,
                        };
                        self.wrap_with("mrow", start, class);
                    }
                    "textcolor" => {
                        let attrs = self.color()?;
                        self.group(depth)?;
                        self.wrap_with("mstyle", start, attrs);
                    }
                    "ensuremath" => {
                        if self.peek() != Some('{') {
                            return Err("expected a braced maths argument".into());
                        }
                        self.read_atom(depth + 1)?;
                    }
                    "cfrac" | "binom" | "dbinom" | "tbinom" | "frac" | "dfrac" | "tfrac" => {
                        let choose = name.ends_with("binom");
                        if choose {
                            self.fence('(');
                        }
                        let fraction = self.output.len();
                        for _ in 0..2 {
                            if matches!(self.peek(), None | Some('}')) {
                                return Err(
                                    "expected a braced maths argument or single token".into()
                                );
                            }
                            self.atom(depth + 1)?;
                        }
                        if choose {
                            self.wrap_with("mfrac", fraction, r#" linethickness="0""#);
                            self.fence(')');
                            self.wrap("mrow", start);
                        } else {
                            self.wrap("mfrac", fraction);
                        }
                        if let Some(style) = match name.chars().next() {
                            Some('d' | 'c') => Some("displaystyle"),
                            Some('t') => Some("textstyle"),
                            _ => None,
                        } {
                            self.wrap_with("mstyle", start, symbols::declaration(style).unwrap());
                        }
                    }
                    "sqrt" => {
                        let indexed = self.index(depth)?;
                        let index = self.output.split_off(start);
                        self.atom(depth + 1)?;
                        if indexed {
                            self.output.extend(index);
                            self.wrap("mroot", start);
                        } else {
                            self.wrap("msqrt", start);
                        }
                    }
                    "parbox" => self.paragraph_box(depth)?,
                    "text" | "makebox" | "mbox" | "textrm" | "operatorname" | "textbf"
                    | "textit" | "textnormal" | "texttt" | "textsf" | "textup" | "textsc"
                    | "emph" => {
                        if name == "operatorname" && self.input.starts_with('*') {
                            self.input = &self.input[1..];
                        }
                        self.text_argument(name, depth)?;
                    }
                    "mod" | "bmod" | "pmod" => {
                        if name == "pmod" {
                            self.leaf("mo", '(');
                        }
                        let op = self.output.len();
                        self.output.push_str("mod");
                        self.function(op);
                        if name == "pmod" {
                            self.atom(depth + 1)?;
                            self.leaf("mo", ')');
                            self.wrap("mrow", start);
                        }
                    }
                    "raisemathbox" => {
                        let offset = dimensions::length(self.literal(name)?)?;
                        self.group(depth)?;
                        let (up, down, distance) = match offset.strip_prefix('-') {
                            Some(d) => ("-", "+", d),
                            None => ("+", "-", offset.as_str()),
                        };
                        self.wrap_with("mpadded", start, &format!(
                            r#" voffset="{offset}" height="{up}{distance}" depth="{down}{distance}""#
                        ));
                    }
                    "hspace" => {
                        if let Some(tail) = self.input.strip_prefix('*') {
                            self.input = tail;
                        }
                        let width = dimensions::length(self.literal(name)?)?;
                        self.wrap_with("mspace", start, &format!(r#" width="{width}""#));
                    }
                    "sin" | "cos" | "tan" | "cot" | "sec" | "csc" | "arcsin" | "arccos"
                    | "arctan" | "sinh" | "cosh" | "tanh" | "coth" | "log" | "ln" | "lg"
                    | "exp" | "arg" | "det" | "dim" | "gcd" | "ker" | "Pr" | "deg" | "hom" => {
                        self.output.push_str(name);
                        self.function(start);
                    }
                    _ => {
                        if let Some(value) =
                            symbols::limits(name).or_else(|| notation::extrema(name))
                        {
                            self.output.push_str(value);
                            self.wrap_with("mo", start, r#" movablelimits="true""#);
                        } else if let Some(ch) = symbols::upright(name) {
                            self.output.push(ch);
                            self.wrap_with("mi", start, r#" mathvariant="normal""#);
                        } else if let Some(ch) = symbols::identifier(name) {
                            if ch.is_uppercase() {
                                self.output.push(ch);
                                self.wrap_with("mi", start, r#" mathvariant="normal""#);
                            } else {
                                self.leaf("mi", ch);
                            }
                        } else if let Some(ch) = symbols::operator(name) {
                            self.leaf("mo", ch);
                        } else {
                            self.notation(name, depth)?;
                        }
                    }
                }
            }
            '*' => self.leaf("mo", '∗'),
            '~' => self.wrap_with("mspace", start, r#" width="0.333333em""#),
            '-' => self.leaf("mo", '−'),
            '0'..='9' => self.leaf("mn", c),
            c if c.is_alphabetic() => self.leaf("mi", c),
            c if "<>+=()[]/,.:|×±≤≥;!?∗\"∈∉∋∌⊂⊆⊃⊇∪∩⊗⊕→←↔⇒⇐⇔∀∃∅∂∇∫∮∑∏∞−⋅≠≡≈∼∝≪≫≤≥∧∨¬⊥∣∥⟨⟩⟦⟧⋯…"
                .contains(c) =>
            {
                self.leaf("mo", c)
            }
            _ => return Err(format!("unexpected {c} in equation")),
        }
        Ok(())
    }
}
