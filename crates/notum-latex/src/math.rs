//! Emit mathematics from the validated expression tree. Only known command
//! spellings enter the output. In particular, operator names can be author text.
use crate::{Result, escape};
use notum_math_syntax::{Element, Kind, MathEnvironment, Tree};
use std::{collections::BTreeMap, sync::LazyLock};

pub(crate) fn render(tree: &Tree) -> Result<String> {
    sequence(&tree.root().children)
}

/// Select the enclosing script style before raising the boxed expression.
pub(crate) const RAISE_PREAMBLE: &str = r"\newcommand{\NotumRaiseMath}[2]{%
  \mathpalette{\NotumRaiseMathBox{#1}}{#2}}
\newcommand{\NotumRaiseMathBox}[3]{\raisebox{#1}{\mathsurround=0pt $#2#3$}}
";

/// Keep the native commands if supplied by the class. Otherwise overlay one
/// closed path on the AMS double or triple integral at the current math size.
pub(crate) const CONTOUR_PREAMBLE: &str = r"\newcommand{\NotumContour}[2]{%
  \vcenter{\hbox{\ooalign{%
    \hfil$#1#2$\hfil\crcr
    \hfil\scalebox{\ifx#2\iint 1.3\else 2.1\fi}[1]{$#1\bigcirc$}\hfil\crcr}}}}
\providecommand{\ooint}{\mathop{\mathpalette\NotumContour\iint}\nolimits}
\providecommand{\oiiint}{\mathop{\mathpalette\NotumContour\iiint}\nolimits}
";

/// The estimate only chooses break opportunities. TeX measures the result
/// with the actual class and fonts, then shrinks only if it still overflows.
pub(crate) const FIT_PREAMBLE: &str = r"\newsavebox{\NotumFormula}
\newcommand{\NotumFit}[1]{%
  \sbox{\NotumFormula}{$\displaystyle #1$}%
  \ifdim\wd\NotumFormula>.91\linewidth
    \resizebox{.91\linewidth}{!}{\usebox{\NotumFormula}}%
  \else
    \usebox{\NotumFormula}%
  \fi}
";

fn weight(e: &Element) -> usize {
    use Kind::*;
    match e.kind {
        Table | Fraction | Under | Over | UnderOver => {
            e.children.iter().map(weight).max().unwrap_or(0) + 1
        }
        Cell => e.children.iter().map(weight).sum::<usize>() + 2,
        Space => match e.attribute("width") {
            Some("2em") => 4,
            _ => 1,
        },
        Operator => e.text().map_or(1, |s| s.chars().count().max(2)),
        _ if e.children.is_empty() => e.text().map_or(1, |s| s.chars().count()),
        _ => e.children.iter().map(weight).sum(),
    }
}

fn budget(narrow: bool) -> usize {
    if narrow { 32 } else { 46 }
}

pub(crate) fn needs_fit(tree: &Tree, narrow: bool) -> bool {
    weight(tree.root()) > budget(narrow)
}

/// Top-level operator indices. The bool marks a space consumed at the break.
pub(crate) fn breaks(tree: &Tree, narrow: bool) -> Vec<(usize, bool)> {
    let nodes = tree.root().children.as_slice();
    // An intentionally separated array and its trailing conditions have
    // an unambiguous line boundary in two-column proceedings.
    let array_gap = narrow
        && matches!(nodes,
        [table,gap,_,..] if table.kind==Kind::Table && columns(table)>=4
            && gap.kind==Kind::Space && gap.attribute("width")==Some("2em"));
    if !array_gap && !needs_fit(tree, narrow) {
        return Vec::new();
    }
    let mut breaks = Vec::new();
    let mut start = 0;
    let mut width = 0;
    let mut depth = 0usize;
    for (i, node) in nodes.iter().enumerate() {
        let top = depth == 0 && i > start && i + 1 < nodes.len();
        // A break may precede a relation or binary operator. Keep scripts,
        // fractions, nested arrays and parenthesised groups intact.
        let gap =
            node.kind == Kind::Space && matches!(node.attribute("width"), Some("1em" | "2em"));
        let operator = node.kind == Kind::Operator
            && matches!(
                node.text(),
                Some("=" | "+" | "−" | "≈" | "≤" | "≥" | "⇒" | "⇔")
            );
        if top && ((array_gap && i == 1) || ((gap || operator) && width >= budget(narrow) * 2 / 3))
        {
            breaks.push((i, gap));
            start = i + usize::from(gap);
            width = 0;
        }
        if node.kind == Kind::Operator {
            match node.text() {
                Some("(" | "[" | "{" | "⟨") => depth += 1,
                Some(")" | "]" | "}" | "⟩") => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        width += weight(node);
    }
    breaks
}

pub(crate) fn display(tree: &Tree, narrow: bool) -> Result<String> {
    let nodes = tree.root().children.as_slice();
    let fit = needs_fit(tree, narrow);
    let breaks = breaks(tree, narrow);
    if !fit && breaks.is_empty() {
        // AMS split requires a surrounding equation. A measured formula is
        // instead set in a math box, where the equivalent aligned is valid.
        if let [grid] = nodes
            && grid.environment == Some(MathEnvironment::Split)
            && grid.attribute("rowlines").is_none()
        {
            return table(grid, Some("split"));
        }
        return render(tree);
    }
    let mut lines = Vec::new();
    let mut start = 0;
    for (i, gap) in breaks {
        lines.push(sequence(&nodes[start..i])?);
        start = i + usize::from(gap);
    }
    lines.push(sequence(&nodes[start..])?);
    let body = if lines.len() > 1 {
        format!(
            r"\begin{{gathered}}{}\end{{gathered}}",
            lines.join(r" \\ {}")
        )
    } else {
        lines.remove(0)
    };
    if fit {
        Ok(format!(r"\NotumFit{{{body}}}"))
    } else {
        Ok(body)
    }
}

// Preserve TeX control word boundaries without adding groups that would
// change the spacing class of relations and large operators.
fn join(parts: impl IntoIterator<Item = Result<String>>) -> Result<String> {
    let mut out = String::new();
    let mut command = false;
    for part in parts {
        let part = part?;
        if part.is_empty() {
            continue;
        }
        if command && part.starts_with(|ch: char| ch.is_ascii_alphabetic()) {
            out.push(' ');
        }
        command = part.ends_with(|ch: char| ch.is_ascii_alphabetic())
            && part
                .trim_end_matches(|ch: char| ch.is_ascii_alphabetic())
                .ends_with('\\');
        out.push_str(&part);
    }
    Ok(out)
}

fn sequence(children: &[Element]) -> Result<String> {
    join(children.iter().map(element))
}

pub(crate) fn symbol(ch: char) -> Result<String> {
    static NAMES: LazyLock<BTreeMap<char, &'static str>> = LazyLock::new(|| {
        let mut map = BTreeMap::new();
        for (name, ch) in notum_math_syntax::symbol_names() {
            map.entry(ch).or_insert(name);
        }
        map
    });

    // Prefer standard LaTeX and AMS spellings for Notum aliases.
    let tex = match ch {
        '−' => "-",
        '∗' => "*",
        '⋅' => r"\cdot",
        '∖' => r"\setminus",
        '⊥' => r"\perp",
        '‖' => r"\Vert",
        '†' => r"\dagger",
        '‡' => r"\ddagger",
        '⟦' => r"[\![",
        '⟧' => r"]\!]",
        '⟪' => r"\langle\!\langle",
        '⟫' => r"\rangle\!\rangle",
        '∌' => r"\not\ni",
        '≢' => r"\not\equiv",
        '≄' => r"\not\simeq",
        '≉' => r"\not\approx",
        '⊄' => r"\not\subset",
        '⊅' => r"\not\supset",
        '⋐' => r"\Subset",
        '⋑' => r"\Supset",
        '↠' => r"\twoheadrightarrow",
        '↞' => r"\twoheadleftarrow",
        '¶' => r"\text{\P}",
        '§' => r"\text{\S}",
        'ο' => "o",
        'Α' => "A",
        'Β' => "B",
        'Ε' => "E",
        'Ζ' => "Z",
        'Η' => "H",
        'Ι' => "I",
        'Κ' => "K",
        'Μ' => "M",
        'Ν' => "N",
        'Ο' => "O",
        'Ρ' => "P",
        'Τ' => "T",
        'Χ' => "X",
        '{' | '}' | '%' | '#' | '$' | '_' | '&' => return Ok(format!(r"\{ch}")),
        '↤' => r"\mathrel{\leftarrow\!\vert}",
        'ℂ' => r"\mathbb{C}",
        'ℍ' => r"\mathbb{H}",
        'ℕ' => r"\mathbb{N}",
        'ℙ' => r"\mathbb{P}",
        'ℚ' => r"\mathbb{Q}",
        'ℝ' => r"\mathbb{R}",
        'ℤ' => r"\mathbb{Z}",
        'ℬ' => r"\mathcal{B}",
        'ℰ' => r"\mathcal{E}",
        'ℱ' => r"\mathcal{F}",
        'ℋ' => r"\mathcal{H}",
        'ℐ' => r"\mathcal{I}",
        'ℒ' => r"\mathcal{L}",
        'ℳ' => r"\mathcal{M}",
        'ℛ' => r"\mathcal{R}",
        '℧' => r"\mho",
        '∆' => r"\Delta",
        'Ω' => r"\Omega",
        'µ' => r"\mu",
        '∎' => r"\blacksquare",
        c if c.is_ascii() => return Ok(c.to_string()),
        _ => {
            let name = NAMES
                .get(&ch)
                .ok_or_else(|| format!("unsupported LaTeX math symbol '{ch}'"))?;
            return Ok(format!(r"\{name}"));
        }
    };
    Ok(tex.into())
}

fn symbols(value: &str) -> Result<String> {
    join(value.chars().map(symbol))
}

fn operator(e: &Element) -> Result<String> {
    let value = e.text().unwrap_or_default();
    if e.attribute("form") == Some("prefix") {
        if e.attribute("mathvariant").is_some() {
            return Ok(format!(
                r"\operatorname{{{}}}",
                variant(e, symbols(value)?)?
            ));
        }
        return Ok(match value {
            "sin" | "cos" | "tan" | "cot" | "sec" | "csc" | "arcsin" | "arccos" | "arctan"
            | "sinh" | "cosh" | "tanh" | "coth" | "log" | "ln" | "lg" | "exp" | "arg" | "det"
            | "dim" | "gcd" | "ker" | "Pr" | "deg" | "hom" => format!(r"\{value}"),
            _ => format!(
                r"\operatorname{{{}}}",
                escape(value).replace('\u{2009}', r"\,")
            ),
        });
    }
    let mut op = match value {
        "lim inf" => r"\liminf".into(),
        "lim sup" => r"\limsup".into(),
        "lim" | "min" | "max" | "sup" | "inf" => format!(r"\{value}"),
        "arg min" | "arg max" => format!(r"\operatorname*{{{}}}", value.replace(' ', r"\,")),
        _ => symbols(value)?,
    };
    if let Some(size) = e.attribute("minsize") {
        op.insert_str(
            0,
            match size {
                "1.2em" => r"\big",
                "1.8em" => r"\Big",
                "2.4em" => r"\bigg",
                "3em" => r"\Bigg",
                _ => "", // A vertical diagram edge
            },
        );
    }
    if e.attribute("movablelimits") == Some("false") {
        op.push_str(r"\limits");
    }
    Ok(op)
}

fn variant(e: &Element, value: String) -> Result<String> {
    let name = match e.attribute("mathvariant") {
        None => return Ok(value),
        Some("normal")
            if e.text().is_some_and(|t| {
                t.chars().count() == 1 && t.starts_with(|c: char| c.is_uppercase() && !c.is_ascii())
            }) =>
        {
            return Ok(value);
        }
        Some("normal") => "mathrm",
        Some("italic") => "mathit",
        Some("double-struck") => "mathbb",
        Some("fraktur") => "mathfrak",
        Some("bold") => "mathbf",
        Some("bold-italic") => "boldsymbol",
        Some("bold-script") => return Ok(format!(r"\boldsymbol{{\mathcal{{{value}}}}}")),
        Some("script") => "mathcal",
        Some("sans-serif") => "mathsf",
        Some("monospace") => "mathtt",
        Some(other) => return Err(format!("unsupported LaTeX math variant '{other}'").into()),
    };
    Ok(format!(r"\{name}{{{value}}}"))
}

fn space(e: &Element) -> String {
    if let (Some(up), Some(down)) = (e.attribute("height"), e.attribute("depth")) {
        return format!(r"\rule[-{down}]{{0pt}}{{\dimexpr {up}+{down}\relax}}");
    }
    match e.attribute("width").unwrap_or("0em") {
        "0em" => "{}",
        "1em" => r"\quad",
        "2em" => r"\qquad",
        "0.166667em" => r"\,",
        "-0.166667em" => r"\!",
        "0.222222em" => r"\:",
        "0.277778em" => r"\;",
        "0.333333em" => r"\ ",
        width => return format!(r"\hspace{{{width}}}"),
    }
    .into()
}

fn accent(mark: &Element) -> Result<&'static str> {
    let wide = mark.attribute("stretchy") == Some("true");
    Ok(match mark.text().unwrap_or_default() {
        "´" => "acute",
        "`" => "grave",
        "ˆ" if wide => "widehat",
        "ˆ" => "hat",
        "˜" if wide => "widetilde",
        "˜" => "tilde",
        "⃗" => "vec",
        "←" => "overleftarrow",
        "↔" => "overleftrightarrow",
        "⃛" => "dddot",
        "→" => "overrightarrow",
        "‾" => "overline",
        "¯" => "bar",
        "˙" => "dot",
        "¨" => "ddot",
        "˘" => "breve",
        "ˇ" => "check",
        "˚" => "mathring",
        "_" => "underline",
        "⏞" => "overbrace",
        "⏟" => "underbrace",
        mark => return Err(format!("unsupported LaTeX accent '{mark}'").into()),
    })
}

fn scripts(e: &Element) -> Result<String> {
    use Kind::*;
    let [base, rest @ ..] = e.children.as_slice() else {
        return Err("missing math script base".into());
    };
    let (lo, hi) = match (e.kind, rest) {
        (Subscript | Under, [lo]) => (Some(lo), None),
        (Superscript | Over, [hi]) => (None, Some(hi)),
        (SubSup | UnderOver, [lo, hi]) => (Some(lo), Some(hi)),
        _ => return Err("invalid math script".into()),
    };
    if e.attribute("accentunder").is_some() && rest[0].text() == Some("˜") {
        return Ok(format!(r"\underset{{\sim}}{{{}}}", element(base)?));
    }
    if e.attribute("accent").is_some() || e.attribute("accentunder").is_some() {
        return Ok(format!(r"\{}{{{}}}", accent(&rest[0])?, element(base)?));
    }
    let stacked = matches!(e.kind, Under | Over | UnderOver);
    let mut out = element(base)?;
    if stacked
        && base.attribute("stretchy").is_some()
        && let Some("→" | "←") = base.text()
    {
        out = if base.text() == Some("→") {
            r"\xrightarrow"
        } else {
            r"\xleftarrow"
        }
        .into();
        if let Some(lo) = lo {
            out.push_str(&format!("[{}]", optional_arg(element(lo)?)));
        }
        out.push_str(&format!(
            "{{{}}}",
            hi.map(element).transpose()?.unwrap_or_default()
        ));
        return Ok(out);
    }
    if stacked && base.attribute("movablelimits").is_none() && !matches!(base.kind, Under | Over) {
        if matches!(base.text(), Some("∫" | "∬" | "∭" | "⨌" | "∮" | "∯" | "∰")) {
            out.push_str(r"\limits");
        } else {
            if let Some(lo) = lo {
                out = format!(r"\underset{{{}}}{{{out}}}", element(lo)?);
            }
            if let Some(hi) = hi {
                out = format!(r"\overset{{{}}}{{{out}}}", element(hi)?);
            }
            return Ok(out);
        }
    } else if !stacked && base.attribute("movablelimits").is_some() {
        out.push_str(r"\nolimits");
    }
    if base.kind == Row || matches!(base.kind, Subscript | Superscript | SubSup) {
        out = format!("{{{out}}}");
    }
    if let Some(lo) = lo {
        out.push_str(&format!("_{{{}}}", element(lo)?));
    }
    if let Some(hi) = hi {
        out.push_str(&format!("^{{{}}}", element(hi)?));
    }
    Ok(out)
}

fn is_fence(e: &Element) -> bool {
    e.attribute("fence") == Some("true")
}

fn row(children: &[Element]) -> Result<String> {
    let left = children.first().filter(|e| is_fence(e));
    let right = children
        .last()
        .filter(|e| is_fence(e) && children.len() > 1);
    if left.is_none() && right.is_none() {
        return sequence(children);
    }
    let inner =
        &children[usize::from(left.is_some())..children.len() - usize::from(right.is_some())];
    let l = left.and_then(Element::text).unwrap_or(".");
    let r = right.and_then(Element::text).unwrap_or(".");
    if let [single] = inner {
        if single.kind == Kind::Fraction
            && single.attribute("linethickness") == Some("0")
            && (l, r) == ("(", ")")
        {
            return fraction(single, "binom");
        }
        if single.kind == Kind::Table && single.attribute("rowlines").is_none() {
            if (l, r) == ("{", ".") && single.attribute("columnalign") == Some("left") {
                let cases = if single.attribute("displaystyle") == Some("true") {
                    "dcases"
                } else {
                    "cases"
                };
                return table(single, Some(cases));
            }
            if single.attributes.is_empty() && columns(single) <= 10 {
                let env = match (l, r) {
                    ("(", ")") => Some("pmatrix"),
                    ("[", "]") => Some("bmatrix"),
                    ("{", "}") => Some("Bmatrix"),
                    ("|", "|") => Some("vmatrix"),
                    ("‖", "‖") => Some("Vmatrix"),
                    _ => None,
                };
                if env.is_some() {
                    return table(single, env);
                }
            }
        }
    }
    let left = format!(r"\left{}", symbols(l)?);
    let right = format!(r"\right{}", symbols(r)?);
    let body = inner.iter().map(|child| {
        let tex = element(child)?;
        Ok(if is_fence(child) {
            format!(r"\middle{tex}")
        } else {
            tex
        })
    });
    join([Ok(left)].into_iter().chain(body).chain([Ok(right)]))
}

fn columns(e: &Element) -> usize {
    e.children.first().map_or(0, |row| {
        row.first_element_child()
            .and_then(|c| c.attribute("columnspan"))
            .and_then(|n| n.parse().ok())
            .unwrap_or(row.children.len())
    })
}

fn alignment(value: Option<&str>) -> char {
    match value {
        Some("right") => 'r',
        Some("left") => 'l',
        _ => 'c',
    }
}

fn border(e: &Element) -> Result<[usize; 4]> {
    if e.attribute("frame") == Some("solid") {
        return Ok([1; 4]);
    }
    let mut sides = [0; 4];
    if let Some(values) = e.attribute("data-frame") {
        let mut values = values.split_whitespace();
        for n in &mut sides {
            *n = values
                .next()
                .and_then(|v| v.parse().ok())
                .filter(|&n| n <= 2)
                .ok_or("invalid array border")?;
        }
    }
    Ok(sides)
}

fn repeated(e: &Element, attribute: &str, index: usize) -> bool {
    e.attribute(attribute)
        .unwrap_or("")
        .split_whitespace()
        .any(|n| n.parse::<usize>() == Ok(index))
}

fn paragraph_box(grid: &Element, size: &str) -> Result<String> {
    let width = grid.attribute("width").ok_or("missing paragraph width")?;
    let size = match size {
        "50%" => r"\tiny ",
        "70%" => r"\scriptsize ",
        "90%" => r"\small ",
        "100%" => "",
        _ => return Err("invalid paragraph size".into()),
    };
    let mut out = format!(r"\parbox{{{width}}}{{{size}");
    for (index, line) in grid.children.iter().enumerate() {
        if index != 0 {
            out.push_str(r" \\ ")
        }
        let body = line
            .first_element_child()
            .and_then(Element::first_element_child)
            .ok_or("missing paragraph line")?;
        for part in &body.children {
            if part.kind == Kind::Text {
                out.push_str(&escape(part.text().unwrap_or("")));
            } else {
                out.push('$');
                out.push_str(&element(part)?);
                out.push('$');
            }
        }
    }
    out.push('}');
    Ok(out)
}

fn table(e: &Element, env: Option<&str>) -> Result<String> {
    let align = e.attribute("columnalign");
    let cols = columns(e);
    let [top, right, bottom, left] = border(e)?;
    let padding = e.attribute("data-array-padding");
    let stretch = e.attribute("data-array-stretch");
    let env = env.unwrap_or_else(|| {
        if e.attribute("rowlines").is_some()
            || e.attribute("columnlines").is_some()
            || padding.is_some()
            || stretch.is_some()
            || top + right + left + bottom > 0
        {
            "array"
        } else if let Some(hint) = e.environment {
            match hint {
                MathEnvironment::Gathered => "gathered",
                MathEnvironment::Split => "aligned",
                MathEnvironment::AlignedAt(_) => "alignedat",
                MathEnvironment::SmallMatrix => "smallmatrix",
                MathEnvironment::Multlined => "multlined",
            }
        } else if e.attribute("columnspacing").is_some() && align.is_some() {
            "aligned"
        } else if align == Some("center") && cols == 1 {
            "substack"
        } else if e.attribute("displaystyle") == Some("true") && cols == 1 {
            "gathered"
        } else if align.is_some() || cols > 10 {
            "array"
        } else {
            "matrix"
        }
    });
    let mut out = if env == "substack" {
        r"\substack{".into()
    } else {
        format!(r"\begin{{{env}}}")
    };
    if let ("alignedat", Some(MathEnvironment::AlignedAt(pairs))) = (env, e.environment) {
        out.push_str(&format!("{{{pairs}}}"));
    }
    if env == "array" {
        let mut lines = e
            .attribute("columnlines")
            .unwrap_or_default()
            .split_whitespace();
        let mut alignments = align.unwrap_or_default().split_whitespace();
        out.push('{');
        out.push_str(&"|".repeat(left));
        for col in 0..cols {
            if col > 0 && lines.next() == Some("solid") {
                out.push('|');
                if repeated(e, "data-double-columnlines", col) {
                    out.push('|');
                }
            }
            out.push(alignment(alignments.next().or(align)));
        }
        out.push_str(&"|".repeat(right));
        out.push('}');
        out.push_str(&r"\hline ".repeat(top));
    }
    let mut rules = e
        .attribute("rowlines")
        .unwrap_or_default()
        .split_whitespace();
    let mut gaps = e
        .attribute("rowspacing")
        .unwrap_or_default()
        .split_whitespace();
    for (i, row) in e.children.iter().enumerate() {
        let cells = if let [cell] = row.children.as_slice()
            && cell.attribute("columnspan").is_some()
        {
            let spec = format!(
                "{}{}{}",
                "|".repeat(left),
                alignment(cell.attribute("columnalign")),
                "|".repeat(right)
            );
            format!(r"\multicolumn{{{cols}}}{{{spec}}}{{{}}}", element(cell)?)
        } else {
            row.children
                .iter()
                .map(element)
                .collect::<Result<Vec<_>>>()?
                .join(" & ")
        };
        if i > 0 {
            out.push_str(r" \\");
            if let Some(gap) = gaps.next()
                && !matches!(gap, "0em" | "0.24em")
            {
                out.push_str(&format!("[{gap}]"));
            }
            if rules.next() == Some("solid") {
                out.push_str(r" \hline");
                if repeated(e, "data-double-rowlines", i) {
                    out.push_str(r"\hline");
                }
            }
            out.push(' ');
        }
        // Avoid accidentally parsing a cell as optional environment/row options.
        if cells.starts_with('[') {
            out.push_str("{}");
        }
        out.push_str(&cells);
    }
    if bottom > 0 {
        out.push_str(r" \\ ");
        out.push_str(&r"\hline ".repeat(bottom));
    }
    if env == "substack" {
        out.push('}');
    } else {
        out.push_str(&format!(r"\end{{{env}}}"));
    }
    if padding.is_some() || stretch.is_some() {
        let mut local = String::from("{");
        if let Some(value) = stretch {
            local.push_str(&format!(r"\renewcommand{{\arraystretch}}{{{value}}}"));
        }
        if let Some(value) = padding {
            local.push_str(&format!(r"\setlength{{\arraycolsep}}{{{value}}}"));
        }
        local.push_str(&out);
        local.push('}');
        return Ok(local);
    }
    Ok(out)
}

fn fraction(e: &Element, name: &str) -> Result<String> {
    let [top, bottom] = e.children.as_slice() else {
        return Err("invalid fraction".into());
    };
    Ok(format!(
        r"\{name}{{{}}}{{{}}}",
        element(top)?,
        element(bottom)?
    ))
}

fn optional_arg(value: String) -> String {
    if value.contains(']') {
        format!("{{{value}}}")
    } else {
        value
    }
}

fn element(e: &Element) -> Result<String> {
    use Kind::*;
    let children = &e.children;
    let value = e.text().unwrap_or_default();
    Ok(match e.kind {
        Math | Cell => sequence(children)?,
        Row => match e.attribute("data-tex-class") {
            Some("rel") => format!(r"\mathrel{{{}}}", row(children)?),
            Some("bin") => format!(r"\mathbin{{{}}}", row(children)?),
            Some("ord") => format!(r"\mathord{{{}}}", row(children)?),
            _ => row(children)?,
        },
        Number => value.into(),
        Identifier => variant(e, symbols(value)?)?,
        Operator => operator(e)?,
        // An isolated Unicode relation inside text still needs the maths
        // font. The surrounding text font may not have the symbol at all.
        Text if value.chars().count() == 1
            && value.starts_with(|c| matches!(c, '\u{2190}'..='\u{22ff}')) =>
        {
            symbols(value)?
        }
        Text if e.attribute("data-small-caps") == Some("true") => {
            format!(r"\text{{\textsc{{{}}}}}", escape(value))
        }
        Text => {
            let cmd = match e.attribute("mathvariant") {
                Some("bold") => "textbf",
                Some("italic") => "textit",
                Some("sans-serif") => "textsf",
                Some("monospace") => "texttt",
                _ => "text",
            };
            let correction =
                if cmd == "textit" && e.attribute("data-italic-correction") == Some("true") {
                    r"\/"
                } else {
                    ""
                };
            format!(r"\{cmd}{{{}{correction}}}", escape(value))
        }
        Space => space(e),
        Padded => {
            let [body] = children.as_slice() else {
                return Err("invalid raised mathematical expression".into());
            };
            let offset = e
                .attribute("voffset")
                .ok_or("missing mathematical raise offset")?;
            format!(r"\NotumRaiseMath{{{offset}}}{{{}}}", element(body)?)
        }
        Fraction if e.attribute("linethickness") == Some("0") => fraction(e, "genfrac{}{}{0pt}{}")?,
        Fraction => fraction(e, "frac")?,
        SquareRoot => format!(r"\sqrt{{{}}}", sequence(children)?),
        Root => {
            let [base, index] = children.as_slice() else {
                return Err("invalid math root".into());
            };
            format!(
                r"\sqrt[{}]{{{}}}",
                optional_arg(element(index)?),
                element(base)?
            )
        }
        Superscript | Subscript | SubSup | Under | Over | UnderOver => scripts(e)?,
        Style
            if matches!(children.as_slice(), [grid]
            if grid.environment == Some(MathEnvironment::SmallMatrix)
                && grid.attribute("rowlines").is_none()) =>
        {
            element(&children[0])?
        }
        Style => {
            if let [grid] = children.as_slice()
                && grid.attribute("data-parbox") == Some("true")
            {
                return paragraph_box(grid, e.attribute("mathsize").unwrap_or("100%"));
            }
            let text = sequence(children)?;
            if let Some(color) = e.attribute("mathcolor").and_then(|v| v.strip_prefix('#')) {
                format!(
                    r"\textcolor[HTML]{{{}}}{{{text}}}",
                    color.to_ascii_uppercase()
                )
            } else if e.attribute("mathsize") == Some("90%") {
                format!(r"\text{{\small$\displaystyle {text}$}}")
            } else if e.attribute("mathvariant").is_some() {
                variant(e, text)?
            } else {
                let style = match (e.attribute("scriptlevel"), e.attribute("displaystyle")) {
                    (Some("2"), _) => "scriptscriptstyle",
                    (Some("1"), _) => "scriptstyle",
                    (_, Some("true")) => "displaystyle",
                    _ => "textstyle",
                };
                format!(r"{{\{style} {text}}}")
            }
        }
        Table => table(e, None)?,
        Enclosure => format!(r"\boxed{{{}}}", sequence(children)?),
        MultiScripts => {
            let [base, marker, lower, upper] = children.as_slice() else {
                return Err("invalid prescripts".into());
            };
            if marker.kind != PreScripts {
                return Err("unsupported LaTeX side scripts".into());
            }
            format!(
                r"\prescript{{{}}}{{{}}}{{{}}}",
                element(upper)?,
                element(lower)?,
                element(base)?
            )
        }
        Empty => "{}".into(),
        TableRow | PreScripts => return Err("unexpected standalone structural math element".into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use notum_math_syntax::{display_tree, inline_tree};

    fn tex(input: &str) -> String {
        render(&display_tree(input, 1).unwrap()).unwrap()
    }

    #[test]
    fn all_registered_single_character_symbols_have_an_export_spelling() {
        for (name, ch) in notum_math_syntax::symbol_names() {
            let spelling = symbol(ch).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(
                !spelling.is_empty() && spelling.is_ascii(),
                "{name}: {spelling}"
            );
        }
    }

    #[test]
    fn native_math_emits_safe_ams_commands() {
        assert_eq!(
            tex(r"\dv{P}{t}=\alpha P+\sqrt[3]{x_i^2} \tag{A}"),
            r"\frac{\mathrm{d}P}{\mathrm{d}t}=\alpha P+\sqrt[3]{x_{i}^{2}}"
        );
        assert_eq!(
            tex(r"\sum_{i=1}^n\binom{n}{i}\sin^2\theta"),
            r"\sum_{i=1}^{n}\binom{n}{i}\sin^{2}\theta"
        );
        assert_eq!(
            tex(r"\hat{x}+\underbrace{a+b}_{n}+\prescript{14}{6}{C}\xrightarrow[\delta]{\beta}N"),
            r"\hat{x}+\underbrace{a+b}_{n}+\prescript{14}{6}{C}\xrightarrow[\delta]{\beta}N"
        );
        assert_eq!(
            tex(r"\left. x\right|_{t=1}+\norm{x}"),
            r"{\left.x\right|}_{t=1}+\left\Vert x\right\Vert"
        );
    }

    #[test]
    fn arrays_and_cases_keep_cells_and_rules() {
        for body in [
            r"\begin{cases}1 & x>0 \\ 0 & \text{otherwise}\end{cases}",
            r"\begin{array}{r|ll}1 & 2 & 3 \\ \hline 4 & 5 & 6\end{array}",
            r"\begin{bmatrix}1 & 2 \\ 3 & 4\end{bmatrix}",
            r"\begin{aligned}x & =2 \\ y & =3\end{aligned}",
        ] {
            assert_eq!(tex(body), body);
        }
        assert_eq!(
            tex(r"\begin{matrix}1&2&3&4&5&6&7&8&9&0&1\end{matrix}"),
            r"\begin{array}{ccccccccccc}1 & 2 & 3 & 4 & 5 & 6 & 7 & 8 & 9 & 0 & 1\end{array}"
        );
    }

    #[test]
    fn formula_text_never_becomes_a_control_word() {
        let tree = inline_tree(r"\operatorname{input}\text{a&b, 5% \{c\}}", "1", true).unwrap();
        assert_eq!(
            render(&tree).unwrap(),
            r"\operatorname{input}\text{a\&b, 5\% \{c\}}"
        );
        assert_eq!(tex(r"\in put"), r"\in put");
        assert_eq!(tex(r"A\text{⋐}B"), r"A\Subset B");
        assert_eq!(tex(r"\ooint_S + \oiiint_V"), r"\ooint_{S}+\oiiint_{V}");
    }
}
