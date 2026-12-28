//! TeX spellings map to Unicode semantic characters. Keep slanted glyph
//! selection in layout so the MathML remains searchable by code point.
// Keep the parser's match dispatch and the editor's spelling index in sync.
macro_rules! symbols {
    ($list:ident, $function:ident($name:ident) -> $ty:ty, {
        $($($key:literal)|+ => $value:expr,)+
    }) => {
        const $list: &[&str] = &[$($($key,)+)+];
        symbols!(@upright $list, $($($key,)+)+);
        pub(super) fn $function($name: &str) -> Option<$ty> {
            Some(match $name {
                $($($key)|+ => $value,)+
                _ => return None,
            })
        }
    };
    (@upright IDENTIFIERS, $($key:literal,)+) => {
        const UPRIGHT: &[&str] = &[$(concat!("up", $key),)+];
    };
    (@upright $list:ident, $($key:literal,)+) => {};
}

symbols! { IDENTIFIERS, identifier(name) -> char, {
        "digamma" => 'ϝ',
        "ell" => 'ℓ',
        "hbar" => 'ℏ',
        "imath" => 'ı',
        "jmath" => 'ȷ',
        "Re" => 'ℜ',
        "Im" => 'ℑ',
        "wp" => '℘',
        "gimel" => 'ℷ',
        "daleth" => 'ℸ',
        "aleph" => 'ℵ',
        "beth" => 'ℶ',
        "alpha" => 'α',
        "beta" => 'β',
        "gamma" => 'γ',
        "delta" => 'δ',
        "epsilon" => 'ϵ',
        "varepsilon" => 'ε',
        "zeta" => 'ζ',
        "eta" => 'η',
        "theta" => 'θ',
        "vartheta" => 'ϑ',
        "iota" => 'ι',
        "kappa" => 'κ',
        "varkappa" => 'ϰ',
        "lambda" => 'λ',
        "mu" => 'μ',
        "nu" => 'ν',
        "xi" => 'ξ',
        "omicron" => 'ο',
        "pi" => 'π',
        "varpi" => 'ϖ',
        "rho" => 'ρ',
        "varrho" => 'ϱ',
        "sigma" => 'σ',
        "varsigma" => 'ς',
        "tau" => 'τ',
        "upsilon" => 'υ',
        "phi" => 'ϕ',
        "varphi" => 'φ',
        "chi" => 'χ',
        "psi" => 'ψ',
        "omega" => 'ω',
        "Alpha" => 'Α',
        "Beta" => 'Β',
        "Gamma" => 'Γ',
        "Delta" => 'Δ',
        "Epsilon" => 'Ε',
        "Zeta" => 'Ζ',
        "Eta" => 'Η',
        "Theta" => 'Θ',
        "Iota" => 'Ι',
        "Kappa" => 'Κ',
        "Lambda" => 'Λ',
        "Mu" => 'Μ',
        "Nu" => 'Ν',
        "Xi" => 'Ξ',
        "Omicron" => 'Ο',
        "Pi" => 'Π',
        "Rho" => 'Ρ',
        "Sigma" => 'Σ',
        "Tau" => 'Τ',
        "Upsilon" => 'Υ',
        "Phi" => 'Φ',
        "Chi" => 'Χ',
        "Psi" => 'Ψ',
        "Omega" => 'Ω',
}}

symbols! { OPERATORS, operator(name) -> char, {
        "llbracket" => '⟦',
        "rrbracket" => '⟧',
        "slash" => '/',
        "vline" => '|',
        "nless" => '≮',
        "ngtr" => '≯',
        "nLeftarrow" => '⇍',
        "nRightarrow" => '⇏',
        "nLeftrightarrow" => '⇎',
        "nleftarrow" => '↚',
        "nrightarrow" => '↛',
        "nleftrightarrow" => '↮',
        "ncong" => '≇',
        "nsimeq" => '≄',
        "nequiv" => '≢',
        "nprec" => '⊀',
        "nsucc" => '⊁',
        "nvdash" => '⊬',
        "langle" => '⟨',
        "rangle" => '⟩',
        "lvert" | "rvert" | "vert" => '|',
        "lVert" | "rVert" | "Vert" => '‖',
        "lceil" => '⌈',
        "rceil" => '⌉',
        "lfloor" => '⌊',
        "rfloor" => '⌋',
        "lbrace" => '{',
        "rbrace" => '}',
        "backslash" => '∖',
        "prime" => '′',
        "dag" | "dagger" => '†',
        "ddag" | "ddagger" => '‡',
        "star" => '⋆',
        "ast" => '∗',
        "bullet" => '•',
        "colon" => ':',
        "cdotp" => '⋅',
        "ldotp" => '.',
        "square" | "Box" => '□',
        "triangle" => '△',
        "diamond" => '⋄',
        "bot" => '⊥',
        "top" => '⊤',
        "setminus" => '∖',
        "smallsetminus" => '∖',
        "amalg" => '⨿',
        "uplus" => '⊎',
        "sqcup" => '⊔',
        "sqcap" => '⊓',
        "sqsubseteq" => '⊑',
        "sqsupseteq" => '⊒',
        "subsetneq" => '⊊',
        "supsetneq" => '⊋',
        "odot" => '⊙',
        "oslash" => '⊘',
        "ominus" => '⊖',
        "bigcirc" => '○',
        "wr" => '≀',
        "boxplus" => '⊞',
        "boxminus" => '⊟',
        "boxtimes" => '⊠',
        "longrightarrow" => '⟶',
        "longleftarrow" => '⟵',
        "longleftrightarrow" => '⟷',
        "Longrightarrow" => '⟹',
        "Longleftarrow" => '⟸',
        "Longleftrightarrow" => '⟺',
        "longmapsto" => '⟼',
        "hookrightarrow" => '↪',
        "hookleftarrow" => '↩',
        "uparrow" => '↑',
        "downarrow" => '↓',
        "updownarrow" => '↕',
        "nearrow" => '↗',
        "searrow" => '↘',
        "swarrow" => '↙',
        "nwarrow" => '↖',
        "rightleftharpoons" => '⇌',
        "rightsquigarrow" => '⇝',
        "iff" => '⟺',
        "implies" => '⟹',
        "impliedby" => '⟸',
        "triangleq" => '≜',
        "doteq" => '≐',
        "leqslant" => '⩽',
        "geqslant" => '⩾',
        "lesssim" => '≲',
        "gtrsim" => '≳',
        "prec" => '≺',
        "succ" => '≻',
        "preceq" => '⪯',
        "succeq" => '⪰',
        "asymp" => '≍',
        "ni" | "owns" => '∋',
        "vdash" => '⊢',
        "models" => '⊨',
        "dashv" => '⊣',
        "bowtie" => '⋈',
        "nmid" => '∤',
        "nparallel" => '∦',
        "nleq" => '≰',
        "ngeq" => '≱',
        "nsim" => '≁',
        "nsubseteq" => '⊈',
        "nsupseteq" => '⊉',
        "varnothing" => '∅',
        "oint" => '∮',
        "iint" => '∬',
        "iiint" => '∭',
        "therefore" => '∴',
        "because" => '∵',
        "angle" => '∠',
        "to" | "rightarrow" => '→',
        "leftarrow" | "gets" => '←',
        "leftrightarrow" => '↔',
        "mapsto" => '↦',
        "Rightarrow" => '⇒',
        "Leftarrow" => '⇐',
        "Leftrightarrow" => '⇔',
        "infty" => '∞',
        "int" => '∫',
        "partial" => '∂',
        "nabla" => '∇',
        "times" => '×',
        "cdot" => '⋅',
        "pm" => '±',
        "mp" => '∓',
        "div" => '÷',
        "circ" => '∘',
        "oplus" => '⊕',
        "otimes" => '⊗',
        "le" | "leq" => '≤',
        "ge" | "geq" => '≥',
        "ne" | "neq" => '≠',
        "ll" => '≪',
        "gg" => '≫',
        "approx" => '≈',
        "equiv" => '≡',
        "sim" => '∼',
        "simeq" => '≃',
        "cong" => '≅',
        "propto" => '∝',
        "perp" => '⊥',
        "parallel" => '∥',
        "mid" => '∣',
        "in" => '∈',
        "notin" => '∉',
        "subset" => '⊂',
        "supset" => '⊃',
        "subseteq" => '⊆',
        "supseteq" => '⊇',
        "emptyset" => '∅',
        "cap" => '∩',
        "cup" => '∪',
        "land" | "wedge" => '∧',
        "lor" | "vee" => '∨',
        "neg" | "lnot" => '¬',
        "forall" => '∀',
        "exists" => '∃',
        "nexists" => '∄',
        "ldots" | "dots" => '…',
        "cdots" => '⋯',
        "vdots" => '⋮',
        "sharp" => '♯',
        "flat" => '♭',
        "natural" => '♮',
        "surd" => '√',
        "preccurlyeq" => '≼',
        "succcurlyeq" => '≽',
        "coloneqq" | "coloneq" => '≔',
        "eqqcolon" | "eqcolon" => '≕',
        "doteqdot" | "Doteq" => '≑',
        "backsimeq" => '⋍',
        "checkmark" => '✓',
        "curvearrowleft" => '↶',
        "curvearrowright" => '↷',
        "S" => '§',
        "P" => '¶',
        "llangle" => '⟪',
        "rrangle" => '⟫',
        "lbrack" => '[',
        "rbrack" => ']',
        "triangleleft" => '◃',
        "triangleright" => '▹',
        "bigtriangleup" => '△',
        "bigtriangledown" => '▽',
        "sqsubset" => '⊏',
        "sqsupset" => '⊐',
        "multimap" => '⊸',
        "leftrightharpoons" => '⇋',
        "leadsto" => '⇝',
        "ooint" => '∯',
        "oiiint" => '∰',
        "iiiint" => '⨌',
        "dotsb" | "dotsm" | "hdots" => '⋯',
        "dotsc" | "dotso" => '…',
        "ddots" => '⋱',
}}

// Large operators whose scripts move below and above in display style.
symbols! { LIMITS, limits(name) -> &str, {
        "sum" => "∑",
        "prod" => "∏",
        "coprod" => "∐",
        "bigotimes" => "⨂",
        "bigoplus" => "⨁",
        "bigodot" => "⨀",
        "bigsqcup" => "⨆",
        "biguplus" => "⨄",
        "bigvee" => "⋁",
        "bigwedge" => "⋀",
        "bigcup" => "⋃",
        "bigcap" => "⋂",
        "liminf" => "lim inf",
        "limsup" => "lim sup",
        "lim" | "min" | "max" | "sup" | "inf" => name,
}}

symbols! { DECLARATIONS, declaration(name) -> &'static str, {
        "displaystyle" => r#" displaystyle="true" scriptlevel="0""#,
        "textstyle" => r#" displaystyle="false" scriptlevel="0""#,
        "scriptstyle" => r#" displaystyle="false" scriptlevel="1""#,
        "scriptscriptstyle" => r#" displaystyle="false" scriptlevel="2""#,
        "scriptsize" => r#" displaystyle="false" scriptlevel="1""#,
        "tiny" => r#" displaystyle="false" scriptlevel="2""#,
        "small" => r#" mathsize="90%""#,
        "rm" | "normalfont" => r#" mathvariant="normal""#,
        "bf" => r#" mathvariant="bold""#,
        "cal" => r#" mathvariant="script""#,
        "it" => r#" mathvariant="italic""#,
        "sf" => r#" mathvariant="sans-serif""#,
        "tt" => r#" mathvariant="monospace""#,
}}

/// Bare TeX command names reserved by the syntax layer. Document definitions
/// can be checked against this list without attempting to parse their bodies.
pub fn is_builtin(name: &str) -> bool {
    upright(name).is_some()
        || operator(name).is_some()
        || identifier(name).is_some()
        || limits(name).is_some()
        || declaration(name).is_some()
        || reserved(name)
}

macro_rules! reserved {
    ($($name:literal)|+) => {
        const RESERVED: &[&str] = &[$($name,)+];
        fn reserved(name: &str) -> bool {
            matches!(name, $($name)|+)
        }
    }
}

reserved! {
    "begin"
        | "end"
        | "atop"
        | "cr"
        | "hline"
        | "nonumber"
        | "IEEEyesnumber"
        | "IEEEnonumber"
        | "notag"
        | "not"
        | "pmb"
        | "mathbfcal"
        | "mathbfscr"
        | "sideset"
        | "cfrac"
        | "makebox"
        | "acute"
        | "grave"
        | "frac"
        | "dfrac"
        | "tfrac"
        | "binom"
        | "dbinom"
        | "tbinom"
        | "over"
        | "choose"
        | "sqrt"
        | "left"
        | "middle"
        | "right"
        | "limits"
        | "nolimits"
        | "displaylimits"
        | "operatorname"
        | "tag"
        | "mathop"
        | "mathrel"
        | "mathord"
        | "mathbin"
        | "raisemathbox"
        | "ensuremath"
        | "color"
        | "textcolor"
        | "arraycolsep"
        | "multicolumn"
        | "parbox"
        | "rule"
        | "boxed"
        | "substack"
        | "overset"
        | "underset"
        | "stackrel"
        | "underbrace"
        | "overbrace"
        | "xrightarrow"
        | "xleftarrow"
        | "boldsymbol"
        | "bm"
        | "mathcal"
        | "mathscr"
        | "mathbf"
        | "mathbb"
        | "mathbbm"
        | "mathds"
        | "mathfrak"
        | "mathsf"
        | "mathtt"
        | "mathit"
        | "mathrm"
        | "text"
        | "mbox"
        | "textrm"
        | "textnormal"
        | "textup"
        | "textsf"
        | "textbf"
        | "texttt"
        | "textit"
        | "textsc"
        | "emph"
        | "bra"
        | "ket"
        | "braket"
        | "hat"
        | "widehat"
        | "tilde"
        | "widetilde"
        | "vec"
        | "bar"
        | "overline"
        | "underline"
        | "dot"
        | "ddot"
        | "dddot"
        | "breve"
        | "mathring"
        | "check"
        | "overrightarrow"
        | "overleftarrow"
        | "overleftrightarrow"
        | "big"
        | "Big"
        | "bigl"
        | "Bigl"
        | "bigr"
        | "Bigr"
        | "bigg"
        | "Bigg"
        | "biggl"
        | "Biggl"
        | "biggr"
        | "Biggr"
        | "quad"
        | "enspace"
        | "qquad"
        | "thinspace"
        | "medspace"
        | "thickspace"
        | "negthinspace"
        | "hspace"
        | "sin"
        | "cos"
        | "tan"
        | "cot"
        | "sec"
        | "csc"
        | "arcsin"
        | "arccos"
        | "arctan"
        | "sinh"
        | "cosh"
        | "tanh"
        | "coth"
        | "log"
        | "ln"
        | "lg"
        | "exp"
        | "arg"
        | "det"
        | "dim"
        | "gcd"
        | "ker"
        | "Pr"
        | "mod"
        | "bmod"
        | "pmod"
        | "deg"
        | "hom"
        | "prescript"
}

/// Bare command names recognised by the syntax layer, including aliases.
pub fn builtin_names() -> impl Iterator<Item = &'static str> {
    [IDENTIFIERS, OPERATORS, LIMITS, DECLARATIONS, RESERVED]
        .into_iter()
        .flatten()
        .copied()
        .chain(
            UPRIGHT
                .iter()
                .copied()
                .filter(|name| upright(name).is_some()),
        )
}

/// Single-character identifier and operator spellings, including aliases.
/// Prefer the first spelling for each character when serialising a tree.
pub fn symbol_names() -> impl Iterator<Item = (&'static str, char)> {
    IDENTIFIERS
        .iter()
        .chain(OPERATORS)
        .chain(LIMITS)
        .filter_map(|&name| {
            let ch = identifier(name).or_else(|| operator(name)).or_else(|| {
                let mut chars = limits(name)?.chars();
                let first = chars.next()?;
                chars.next().is_none().then_some(first)
            })?;
            Some((name, ch))
        })
}

/// Greek upright letters retain their plain Unicode value in MathML.
pub(super) fn upright(name: &str) -> Option<char> {
    let base = name.strip_prefix("up")?;
    identifier(base)
        .filter(|c| ('Α'..='ω').contains(c) || matches!(c, 'ϵ' | 'ϑ' | 'ϰ' | 'ϖ' | 'ϱ' | 'ϕ'))
}

/// Only negate relations with a known single-codepoint counterpart.
pub(super) fn negated(c: char) -> Option<char> {
    Some(match c {
        '=' => '≠',
        '<' => '≮',
        '>' => '≯',
        '≤' => '≰',
        '≥' => '≱',
        '∈' => '∉',
        '∋' => '∌',
        '∥' => '∦',
        '∣' => '∤',
        '∼' => '≁',
        '≡' => '≢',
        '≃' => '≄',
        '≅' => '≇',
        '≈' => '≉',
        '⊂' => '⊄',
        '⊃' => '⊅',
        '⊆' => '⊈',
        '⊇' => '⊉',
        '≺' => '⊀',
        '≻' => '⊁',
        '→' => '↛',
        '←' => '↚',
        '↔' => '↮',
        '⇒' => '⇏',
        '⇐' => '⇍',
        '⇔' => '⇎',
        '⊢' => '⊬',
        _ => return None,
    })
}
