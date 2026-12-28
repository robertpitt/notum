//! A small token vocabulary for round-tripping safe mathematical calls.
use crate::math;
use notum_model::MathSource;
use std::{collections::BTreeSet, fmt::Write, sync::LazyLock};

// Keep validated letters separate from executable TeX control sequences.
// Even a user-defined name cannot hide one of the importer's forbidden
// operations, interfere with conditional scanning, or replace our helpers.
pub(super) fn portable_name(name: &str) -> bool {
    const RESERVED: &str = "
        input include includegraphics write openin openout read special csname catcode
        directlua usepackage def edef xdef gdef let futurelet expandafter newcommand
        renewcommand providecommand relax else or fi outer loop repeat begingroup makeatletter
        makeatother";
    !["if", "end", "Notum", "notum"]
        .iter()
        .any(|p| name.starts_with(p))
        && !RESERVED.split_ascii_whitespace().any(|s| s == name)
}

// A parameter discarded by native expansion must never smuggle raw TeX into
// the handoff. Emit only known common TeX/AMS spellings and canonical symbols.
static COMMANDS: LazyLock<BTreeSet<&str>> = LazyLock::new(|| {
    const AMS: &str = "
        frac dfrac tfrac binom sqrt left right middle langle rangle lVert rVert lvert rvert
        vert Vert mathbf mathbb mathcal mathrm mathsf mathit mathfrak mathtt boldsymbol
        operatorname mathrel mathop limits nolimits overline underline widetilde widehat hat
        tilde vec bar dot ddot quad qquad cdot sin cos tan ln log exp lim min max sup inf det
        ker gcd arg dim Pr mathring acute grave check breve dddot mathbin mathord text
        textnormal textit textsf textbf texttt textrm makebox colon textup mbox rm bf sf tt it
        cal normalfont ensuremath overset underset stackrel sideset substack to rightarrow le
        leq ge geq ne neq ldots cdots dots lbrace rbrace neg dag ddag big bigl bigr Big Bigl
        Bigr bigg biggl biggr Bigg Biggl Biggr coloneqq implies iff ast vee wedge
        Leftrightarrow models slash not over choose tiny limsup liminf xrightarrow xleftarrow
        underbrace overbrace smallsetminus top perp mid displaystyle textstyle scriptstyle
        scriptscriptstyle prescript";
    notum_math_syntax::symbol_names()
        .filter_map(|(name, ch)| {
            (math::symbol(ch).ok()?.strip_prefix('\\') == Some(name)).then_some(name)
        })
        .chain(AMS.split_ascii_whitespace())
        .collect()
});

type Input<'a> = std::iter::Peekable<std::str::Chars<'a>>;

fn arity(name: &str) -> usize {
    match name {
        "prescript" => 3,
        "frac" | "dfrac" | "tfrac" | "binom" | "overset" | "underset" | "stackrel" => 2,
        "sqrt" | "mathbf" | "mathrm" | "mathsf" | "mathit" | "mathbb" | "mathcal" | "mathscr"
        | "mathds" | "mathbbm" | "mathfrak" | "mathtt" | "pmb" | "bm" | "boldsymbol"
        | "overline" | "underline" | "widehat" | "widetilde" | "hat" | "tilde" | "vec" | "bar"
        | "dot" | "ddot" | "dddot" | "mathring" | "acute" | "grave" | "check" | "breve"
        | "mathrel" | "mathbin" | "mathord" | "mathop" | "overbrace" | "underbrace"
        | "ensuremath" => 1,
        _ => 0,
    }
}

// These expansions have the same boundary with and without an extra pair
// of argument braces. In particular, never treat a scripted name such as
// x_i or an algebraic sum as a single token.
fn single_atom(source: &MathSource, name: &str) -> bool {
    let Some(cmd) = source
        .declarations()
        .find(|cmd| cmd.name == name && cmd.args == 0)
    else {
        return false;
    };
    let mut value = cmd.body.trim();
    if let Some(word) = value.strip_prefix('\\') {
        if notum_math_syntax::symbol_names().any(|(s, _)| s == word) {
            return true;
        }
        let Some((style, body)) = word.split_once('{') else {
            return false;
        };
        if !matches!(
            style,
            "mathscr" | "mathcal" | "mathbb" | "mathbf" | "mathsf" | "mathrm"
        ) {
            return false;
        }
        value = body.strip_suffix('}').unwrap_or("");
    } else if let Some(inner) = value.strip_prefix('{').and_then(|v| v.strip_suffix('}')) {
        value = inner;
    }
    value.len() == 1 && value.as_bytes()[0].is_ascii_alphanumeric()
}

// TeX grabs a single unbraced token *before* expansion. For example a macro
// expanding to x+y after sqrt may put the +y inside the radical on export.
fn check_binding(source: &MathSource, name: &str, mut rest: Input<'_>) -> Option<()> {
    let mut count = arity(name);
    if source.declares(name)
        && let Some(cmd) = source
            .declarations()
            .find(|cmd| cmd.name == name && cmd.args == 0)
        && let Some(forwarded) = cmd.body.strip_prefix('\\')
    {
        count = arity(forwarded);
    }
    let mut optional = name == "sqrt";
    while count != 0 {
        let Some(next) = rest.find(|c| !c.is_ascii_whitespace()) else {
            break; // A forwarding alias can consist of the command alone.
        };
        if next == '{' || (optional && next == '[') {
            let mut depth = usize::from(next == '{');
            loop {
                match rest.next()? {
                    '\\' => {
                        rest.next()?;
                    }
                    '{' => depth += 1,
                    '}' => {
                        depth = depth.checked_sub(1)?;
                        if depth == 0 && next == '{' {
                            break;
                        }
                    }
                    ']' if depth == 0 => break,
                    _ => {}
                }
            }
            if next == '[' {
                optional = false;
                continue;
            }
        } else if next == '\\' {
            let arg: String =
                std::iter::from_fn(|| rest.next_if(char::is_ascii_alphabetic)).collect();
            if (source.declares(&arg) && !single_atom(source, &arg))
                || source.shorthand(&arg).is_some()
                || arity(&arg) != 0
            {
                return None;
            }
        } else if next == '#' {
            return None;
        }
        count -= 1;
    }
    Some(())
}

/// Serialise only plain mathematical tokens. Refuse unsupported constructs
/// even in unused arguments and defaults. No comments, active characters,
/// arbitrary environments, unbalanced groups or TeX's double-caret escapes.
pub(super) fn tokens(input: &str, source: Option<&MathSource>, params: usize) -> Option<String> {
    if input.contains("^^") {
        return None;
    }
    let mut output = String::new();
    let mut chars = input.trim().chars().peekable();
    let mut depth = 0usize;
    let mut grids = Vec::new();
    let mut stacks = Vec::new();
    let mut text = Vec::new();
    let mut fences = Vec::new();
    while let Some(ch) = chars.next() {
        if depth > 64 || grids.len() > 64 {
            return None;
        }
        match ch {
            '₀'..='₉' if text.last().is_none_or(|&(_, math)| math) => {
                // One native subscript run is one TeX argument, even when
                // multiple adjacent Unicode digits follow a custom alias.
                output.push_str("_{");
                let mut digit = ch;
                loop {
                    output.push((b'0' + (digit as u32 - '₀' as u32) as u8) as char);
                    let Some(next) = chars.next_if(|c| ('₀'..='₉').contains(c)) else {
                        break;
                    };
                    digit = next;
                }
                output.push('}');
                continue;
            }
            '\\' => {
                if chars.peek().is_some_and(|c| {
                    ",:;!|{} /&_".contains(*c)
                        || (*c == '#' && params == 0)
                        || (*c == '\\' && (!grids.is_empty() || !stacks.is_empty()))
                }) {
                    output.push('\\');
                    output.push(chars.next()?);
                    continue;
                }
                let name: String =
                    std::iter::from_fn(|| chars.next_if(char::is_ascii_alphabetic)).collect();
                if let Some(source) = source {
                    check_binding(source, &name, chars.clone())?;
                }
                if chars.peek() == Some(&'{') {
                    match name.as_str() {
                        "substack" => stacks.push(depth + 1),
                        "text" | "mbox" | "makebox" => text.push((depth + 1, false)),
                        _ => {}
                    }
                }
                if matches!(name.as_str(), "parbox" | "hspace" | "raisemathbox") {
                    let star = if name == "hspace" && chars.next_if_eq(&'*').is_some() {
                        "*"
                    } else {
                        ""
                    };
                    let length = dimension(&mut chars, params)?;
                    match name.as_str() {
                        "parbox" => {
                            if chars.peek() != Some(&'{') {
                                return None;
                            }
                            text.push((depth + 1, false));
                            stacks.push(depth + 1);
                            write!(output, r"\parbox{{{length}}}").ok()?;
                        }
                        "hspace" => write!(output, r"\hspace{star}{{{length}}}").ok()?,
                        _ => write!(output, r"\NotumRaiseMath{{{length}}}").ok()?,
                    }
                } else if matches!(name.as_str(), "bra" | "ket" | "braket") {
                    if chars.peek() != Some(&'{') {
                        return None;
                    }
                    output.push_str(if name == "ket" {
                        r"\left\lvert"
                    } else {
                        r"\left\langle"
                    });
                    fences.push((
                        depth + 1,
                        if name == "bra" {
                            r"\right\rvert "
                        } else {
                            r"\right\rangle "
                        },
                    ));
                } else if name == "begin" || name == "end" {
                    // Require a literal, balanced environment at this brace depth.
                    // Split needs equation as a direct parent. Its aligned form
                    // also works when the display has to be measured in a box.
                    if chars.next()? != '{' {
                        return None;
                    }
                    let env: String =
                        std::iter::from_fn(|| chars.next_if(char::is_ascii_alphabetic)).collect();
                    if chars.next()? != '}' {
                        return None;
                    }
                    let tex = match env.as_str() {
                        "split" => "aligned",
                        "aligned" | "gathered" | "cases" | "pmatrix" | "bmatrix" | "matrix"
                        | "vmatrix" | "array" => &env,
                        _ => return None,
                    };
                    write!(output, r"\{name}{{{tex}}}").ok()?;
                    if name == "begin" {
                        if env == "array" {
                            if chars.next()? != '{' {
                                return None;
                            }
                            let spec: String =
                                std::iter::from_fn(|| chars.next_if(|c| "lrc| ".contains(*c)))
                                    .collect();
                            if chars.next()? != '}' || !spec.contains(['l', 'r', 'c']) {
                                return None;
                            }
                            write!(output, "{{{spec}}}").ok()?;
                        }
                        grids.push((env, depth));
                    } else if grids.pop()? != (env, depth) {
                        return None;
                    }
                } else if let Some(value) = source.and_then(|s| s.shorthand(&name)) {
                    output.push_str(&tokens(value, None, 0)?);
                } else if COMMANDS.contains(name.as_str())
                    || source.is_some_and(|s| s.declares(&name))
                {
                    output.push('\\');
                    output.push_str(&name);
                } else {
                    // Use the same portable families as the expanded writer.
                    output.push_str(match name.as_str() {
                        "bm" | "pmb" => r"\boldsymbol",
                        "mathscr" => r"\mathcal",
                        "mathds" | "mathbbm" => r"\mathbb",
                        "hdots" => r"\ldots",
                        _ => return None,
                    });
                }
                continue;
            }
            '#' => {
                let index = chars.next()?.to_digit(10)? as usize;
                if index == 0 || index > params {
                    return None;
                }
                write!(output, "#{index}").ok()?;
                continue;
            }
            '{' => depth += 1,
            '}' => {
                if stacks.last() == Some(&depth) {
                    stacks.pop();
                }
                if text.last().is_some_and(|&(level, _)| depth == level) && text.pop()?.1 {
                    return None;
                }
                depth = depth.checked_sub(1)?;
                if grids.last().is_some_and(|(_, level)| depth < *level) {
                    return None;
                }
                if fences.last().is_some_and(|&(level, _)| level == depth + 1) {
                    output.push('}');
                    output.push_str(fences.pop()?.1);
                    continue;
                }
            }
            '&' if !grids.is_empty() => {}
            '$' if chars.peek() != Some(&'$') => {
                let (level, math) = text.last_mut()?;
                if *level != depth {
                    return None;
                }
                output.push_str(if *math { r"\)" } else { r"\(" });
                *math = !*math;
                continue;
            }
            '~' => {
                output.push_str(r"\ ");
                continue;
            }
            c if c.is_ascii_whitespace() => {
                if !output.ends_with(' ') {
                    output.push(' ');
                }
                continue;
            }
            c if c.is_ascii_alphanumeric() || "+-=*/(),.:;<>[]!?|'^_".contains(c) => {}
            _ => return None,
        }
        output.push(ch);
    }
    (depth == 0 && grids.is_empty()).then_some(output)
}

// A width is a literal dimension or a single checked replacement parameter.
// In particular a length may not change grouping or introduce a control word.
fn dimension(input: &mut Input<'_>, params: usize) -> Option<String> {
    if input.next()? != '{' {
        return None;
    }
    let value: String = std::iter::from_fn(|| input.next_if(|&c| c != '}'))
        .take(48)
        .collect();
    if input.next()? != '}' {
        return None;
    }
    let value = value.trim();
    if let Some(marker) = value.strip_prefix('#') {
        let index = marker.parse::<usize>().ok()?;
        return (marker.len() == 1 && (1..=params).contains(&index)).then(|| value.to_owned());
    }
    let (n, unit) = value.split_at(value.find(|c: char| c.is_ascii_alphabetic())?);
    let n: f64 = n.trim().parse().ok()?;
    let scale = match unit {
        "pt" | "bp" => 1.,
        "em" | "ex" => 10.,
        "in" => 72.,
        "cm" => 72. / 2.54,
        "mm" => 72. / 25.4,
        _ => return None,
    };
    (n.abs() * scale <= 200.).then(|| format!("{n}{unit}"))
}
