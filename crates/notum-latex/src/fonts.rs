//! Use the verified, redistributable Notum faces only for their own script runs.
use crate::{Project, Result, Settings, Template, escape_plain};
use notum_fonts::{FALLBACK_NAMES, FontSet, bundled_fallbacks};
use notum_model::{Block, Paper};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Script {
    Arabic,
    Han,
    Cyrillic,
    Greek,
    Hebrew,
}

impl Script {
    fn rtl(self) -> bool {
        matches!(self, Self::Arabic | Self::Hebrew)
    }

    fn command(self) -> &'static str {
        match self {
            Self::Arabic => r"\NotumArabic{",
            Self::Han => r"\NotumHan{",
            Self::Cyrillic => r"\NotumCyrillic{",
            Self::Greek => r"\NotumGreek{",
            Self::Hebrew => r"\NotumHebrew{",
        }
    }
}

fn script(ch: char) -> Option<Script> {
    match ch {
        '\u{0600}'..='\u{06ff}'
        | '\u{0750}'..='\u{077f}'
        | '\u{0870}'..='\u{08ff}'
        | '\u{fb50}'..='\u{fdff}'
        | '\u{fe70}'..='\u{feff}' => Some(Script::Arabic),
        '\u{3000}'..='\u{303f}'
        | '\u{3400}'..='\u{4dbf}'
        | '\u{4e00}'..='\u{9fff}'
        | '\u{f900}'..='\u{faff}'
        | '\u{ff01}'..='\u{ff60}' => Some(Script::Han),
        '\u{0400}'..='\u{052f}' | '\u{2de0}'..='\u{2dff}' | '\u{a640}'..='\u{a69f}' => {
            Some(Script::Cyrillic)
        }
        '\u{0370}'..='\u{03ff}' | '\u{1f00}'..='\u{1fff}' => Some(Script::Greek),
        '\u{0590}'..='\u{05ff}' | '\u{fb1d}'..='\u{fb4f}' => Some(Script::Hebrew),
        _ => None,
    }
}

// Use ordinary LaTeX math commands for scientific symbols even in text.
// Limit this to the core vocabulary, since an article may have no AMS packages.
fn scientific(ch: char) -> Option<String> {
    Some(match ch {
        '∅' => r"\emptyset".into(),
        'µ' => r"\mu".into(),
        '°' => r"{}^{\circ}".into(),
        '℃' => r"{}^{\circ}\mathrm{C}".into(),
        '℉' => r"{}^{\circ}\mathrm{F}".into(),
        'Ω' => r"\Omega".into(),
        '¹' => "{}^1".into(),
        '²' => "{}^2".into(),
        '³' => "{}^3".into(),
        '⁰' | '⁴'..='⁹' => format!("{{}}^{}", ch as u32 - '⁰' as u32),
        '₀'..='₉' => format!("{{}}_{}", ch as u32 - '₀' as u32),
        '⁻' => "{}^-".into(),
        'Α'..='Ω' | 'α'..='ω' => crate::math::symbol(ch).ok()?,
        c if "±−∓×÷≤≥≠≈≡∞∂∇∑∫∏∈∉∝⋅∼→←↑↓↔⇒⇔ℏϵϕϖϱϑ⋆∗′".contains(c) => {
            crate::math::symbol(c).ok()?
        }
        _ => return None,
    })
}

pub(crate) fn needs_fallback(text: &str) -> bool {
    !text.is_ascii()
        && text
            .chars()
            .any(|ch| script(ch).is_some() || scientific(ch).is_some())
}

pub(crate) fn escape(text: &str) -> String {
    encode(text, false)
}

// Protect generated macros from BibTeX's case conversion and initial extraction.
pub(crate) fn bib_text(text: &str) -> String {
    encode(text, true)
}

fn plain_run(out: &mut String, text: &str, mixed: bool) {
    // An inner Latin phrase must still read left-to-right in an RTL paragraph.
    // Isolate the complete phrase so word order as well as glyph order survives.
    let plain = escape_plain(text);
    if mixed && text.chars().any(char::is_alphabetic) {
        out.push_str(r"\NotumLTR{");
        out.push_str(&plain);
        out.push('}');
    } else {
        out.push_str(&plain);
    }
}

fn encode(text: &str, bib: bool) -> String {
    if text.is_ascii() {
        return escape_plain(text);
    }
    let mut out = String::with_capacity(text.len());
    // Keep sentence punctuation on the base direction's side. A full RTL
    // sentence includes its last stop, while an embedded name does not.
    let rtl = !bib
        && text
            .chars()
            .find(|ch| ch.is_alphabetic())
            .and_then(script)
            .is_some_and(Script::rtl);
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((pos, ch)) = chars.next() {
        let face = script(ch);
        // Keep β as a scientific symbol in "β = 2", while a Greek word
        // stays in its text font, with case, accents and word spacing intact.
        let word = face == Some(Script::Greek)
            && chars
                .peek()
                .is_some_and(|&(_, next)| script(next) == face || combining(next));
        let math = if word { None } else { scientific(ch) };
        if face.is_none() && math.is_none() {
            continue;
        }
        plain_run(&mut out, &text[start..pos], rtl);
        start = pos + ch.len_utf8();
        if bib {
            out.push('{');
        }
        if let Some(value) = math {
            if bib {
                out.push_str(&format!(r"\ensuremath{{{value}}}"));
            } else {
                // Hyperref needs a text alternative for headings and PDF metadata.
                out.push_str(&format!(
                    r"\texorpdfstring{{\ensuremath{{{value}}}}}{{\unichar{{{}}}}}",
                    ch as u32
                ));
            }
        } else if let Some(face) = face {
            out.push_str(face.command());
            // BibTeX author commas and "and" are structural separators.
            while let Some(&(i, next)) = chars.peek() {
                if script(next) == Some(face)
                    || combining(next)
                    || (face.rtl() && (next.is_ascii_digit() || (rtl && ".,:!?".contains(next))))
                {
                    start = i + next.len_utf8();
                } else if next != ' ' {
                    break;
                }
                chars.next();
            }
            out.push_str(&escape_plain(&text[pos..start]));
            out.push('}');
        }
        if bib {
            out.push('}');
        }
    }
    plain_run(&mut out, &text[start..], rtl);
    out
}

fn combining(ch: char) -> bool {
    matches!(ch, '\u{0300}'..='\u{036f}' | '\u{200c}' | '\u{200d}')
}

// Never interpolate language tags into TeX. Keep aliases separate from the
// finite set of package options and direction controls they select.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Language {
    Babel(&'static str),
    Rtl,
    Han,
}

fn language(tag: &str) -> Option<Language> {
    use Language::*;
    Some(match tag.to_ascii_lowercase().as_str() {
        "en" | "english" => Babel("english"),
        "en-us" | "american" => Babel("american"),
        "en-gb" | "british" => Babel("british"),
        "de" | "de-de" | "ngerman" | "german" => Babel("ngerman"),
        "fr" | "fr-fr" | "french" => Babel("french"),
        "it" | "it-it" | "italian" => Babel("italian"),
        "nl" | "nl-nl" | "dutch" => Babel("dutch"),
        "es" | "es-es" | "spanish" => Babel("spanish"),
        "pt" | "pt-pt" | "portuguese" => Babel("portuguese"),
        "pt-br" | "brazilian" => Babel("brazilian"),
        "ru" | "ru-ru" | "russian" => Babel("russian"),
        "uk" | "uk-ua" | "ukrainian" => Babel("ukrainian"),
        "el" | "el-gr" | "greek" => Babel("greek"),
        "he" | "he-il" | "hebrew" | "ar" | "arabic" | "fa" | "persian" | "ur" => Rtl,
        "zh" | "zh-hans" | "zh-hant" | "zh-cn" | "zh-tw" | "chinese" => Han,
        _ => return None,
    })
}

pub(crate) fn paragraph(text: String, b: &Block, default: Option<&str>) -> String {
    match b.language.as_deref().or(default).and_then(language) {
        Some(Language::Rtl)
            if text.contains(r"\NotumArabic{") || text.contains(r"\NotumHebrew{") =>
        {
            format!(r"{{\raggedleft \NotumRTL{{{text}}}\par}}")
        }
        Some(Language::Rtl) => format!(r"{{\raggedleft {text}\par}}"),
        Some(Language::Babel(name)) if b.language.is_some() => {
            format!(r"\foreignlanguage{{{name}}}{{{text}}}")
        }
        _ => text,
    }
}

fn languages(
    setup: &mut String,
    out: &mut Project,
    settings: &Settings,
    paper: &Paper,
) -> Result<()> {
    let target = settings.language.as_deref().or(paper.language.as_deref());
    let main = target.and_then(language);
    if settings.language.is_some() && main.is_none() {
        return Err(
            "unsupported LaTeX language. Choose a supported language tag such as en-GB, de or fr"
                .into(),
        );
    }
    let mut unknown = target.is_some() && main.is_none();
    let mut names = BTreeSet::new();
    for tag in paper.blocks.iter().filter_map(|b| b.language.as_deref()) {
        match language(tag) {
            Some(Language::Babel(name)) => {
                names.insert(name);
            }
            None => unknown = true,
            _ => {}
        }
    }
    if unknown {
        out.warnings.push("No LaTeX hyphenation mapping for one or more language tags. Check the document language and installed patterns.".into());
    }
    if !names.is_empty() || matches!(main, Some(Language::Babel(_))) {
        let main = if let Some(Language::Babel(name)) = main {
            name
        } else {
            "english"
        };
        names.remove(main);
        // Babel's last option is the main language. Disable active punctuation
        // so literal quotes, URLs and mathematics retain their meaning.
        let options = names
            .into_iter()
            .chain([main])
            .collect::<Vec<_>>()
            .join(",");
        setup.push_str(&format!(
            "\\usepackage[shorthands=off,{options}]{{babel}}\n"
        ));
        // Babel supplies translated labels for figures, tables and abstracts.
        // Those labels never pass through the writer's script-run macros.
        if matches!(main, "russian" | "ukrainian" | "greek") {
            setup.push_str(&format!("\\babelfont[{main}]{{rm}}{LIBERTINE_FONT}\n"));
        }
    }
    Ok(())
}

const FONT_SETUP: &str = r"\ifdefined\XeTeXversion\else
  \ifdefined\luatexversion\else
    \PackageError{notum}{Use XeLaTeX or LuaLaTeX for multilingual text}{Keep the supplied font files beside the source.}
  \fi
\fi
\ifdefined\newfontfamily\else
\usepackage[no-math]{fontspec}
\fi
";

const BIDI_SETUP: &str = r"\ifdefined\XeTeXversion
  \TeXXeTstate=1
  \DeclareRobustCommand{\NotumRTL}[1]{\leavevmode{\beginR #1\endR}}
  \DeclareRobustCommand{\NotumLTR}[1]{\leavevmode{\beginL #1\endL}}
\else
  \DeclareRobustCommand{\NotumRTL}[1]{\leavevmode{\textdir TRT #1}}
  \DeclareRobustCommand{\NotumLTR}[1]{\leavevmode{\textdir TLT #1}}
\fi
\AtBeginDocument{\pdfstringdefDisableCommands{\def\NotumRTL#1{#1}\def\NotumLTR#1{#1}}}
";

const ARABIC_SETUP: &str = r"\ifdefined\XeTeXversion
  \newfontfamily\NotumArabicFont[Script=Arabic]{NotumArabic-Regular.ttf}
  \DeclareRobustCommand{\NotumArabic}[1]{\leavevmode{\normalfont\NotumArabicFont\beginR #1\endR}}
\else
  \newfontfamily\NotumArabicFont[Script=Arabic,Renderer=HarfBuzz]{NotumArabic-Regular.ttf}
  \DeclareRobustCommand{\NotumArabic}[1]{\leavevmode{\normalfont\NotumArabicFont\textdir TRT #1}}
\fi
\AtBeginDocument{\pdfstringdefDisableCommands{\def\NotumArabic#1{#1}}}
";
const HAN_SETUP: &str = r#"\newfontfamily\NotumHanFont{NotumHan-Regular.ttf}
\DeclareRobustCommand{\NotumHan}[1]{{\normalfont\NotumHanFont\ifdefined\XeTeXversion\XeTeXlinebreaklocale "zh" \fi#1}}
\AtBeginDocument{\pdfstringdefDisableCommands{\def\NotumHan#1{#1}}}
"#;

// Supplied by the Linux Libertine package in TeX distributions. Use
// filenames so a project doesn't depend on an OS font registration.
const LIBERTINE_FONT: &str = "[BoldFont=LinLibertine_RB.otf,ItalicFont=LinLibertine_RI.otf,BoldItalicFont=LinLibertine_RBI.otf]{LinLibertine_R.otf}";
const HEBREW_SETUP: &str = r"\ifdefined\XeTeXversion
  \DeclareRobustCommand{\NotumHebrew}[1]{\leavevmode{\NotumScriptFont\beginR #1\endR}}
\else
  \DeclareRobustCommand{\NotumHebrew}[1]{\leavevmode{\NotumScriptFont\textdir TRT #1}}
\fi
\AtBeginDocument{\pdfstringdefDisableCommands{\def\NotumHebrew#1{#1}}}
";

// IEEEtran selects the legacy ptm family. In TU encoding use the
// Times-compatible face supplied by TeX Live.
const IEEE_UNICODE: &str = r"\usepackage{iftex}
\ifPDFTeX\else
  \usepackage[no-math]{fontspec}
  \setmainfont{texgyretermes}[Extension=.otf,UprightFont=*-regular,
    BoldFont=*-bold,ItalicFont=*-italic,BoldItalicFont=*-bolditalic]
\fi
";

pub(crate) fn prepare(out: &mut Project, options: &Settings, paper: &Paper) -> Result<()> {
    let mut used = BTreeSet::new();
    match options
        .language
        .as_deref()
        .or(paper.language.as_deref())
        .and_then(language)
    {
        Some(Language::Babel("russian" | "ukrainian")) => {
            used.insert(Script::Cyrillic);
        }
        Some(Language::Babel("greek")) => {
            used.insert(Script::Greek);
        }
        _ => {}
    }
    let mut glyphs = BTreeSet::new();
    let mut uncovered = BTreeSet::new();
    let bib = out
        .files
        .get("references.bib")
        .map(Vec::as_slice)
        .unwrap_or_default();
    for line in out
        .source
        .lines()
        .chain(std::str::from_utf8(bib)?.lines())
        .filter(|line| !line.starts_with('%'))
    {
        for ch in line.chars().filter(|&ch| ch > '\u{024f}') {
            if let Some(face) = script(ch) {
                used.insert(face);
                if matches!(face, Script::Arabic | Script::Han) {
                    glyphs.insert((usize::from(face == Script::Han), ch));
                }
            } else if !matches!(ch, '\u{2000}'..='\u{206f}') {
                uncovered.insert(ch);
            }
        }
    }
    let mut setup = String::new();
    if out.source.contains(r"\textcolor[HTML]") {
        setup.push_str("\\usepackage{xcolor}\n");
    }
    let raised = r"\NotumRaiseMath{";
    if out.source.contains(raised) || bib.windows(raised.len()).any(|s| s == raised.as_bytes()) {
        setup.push_str(crate::math::RAISE_PREAMBLE);
    }
    if [r"\ooint", r"\oiiint"].iter().any(|name| {
        out.source.contains(name) || bib.windows(name.len()).any(|s| s == name.as_bytes())
    }) {
        if options.template != Template::Acm && !out.source.contains(r"\usepackage{graphicx}") {
            setup.push_str("\\usepackage{graphicx}\n");
        }
        setup.push_str(crate::math::CONTOUR_PREAMBLE);
    }
    if bib.windows(2).any(|v| v == b"{$") && !out.source.contains(r"\usepackage{mathtools") {
        setup.push_str(if options.template == Template::Acm {
            "\\usepackage{mathtools}\n"
        } else {
            "\\usepackage{mathtools,amssymb}\n"
        });
    }
    if options.template == Template::Ieee && !options.body_only {
        setup.push_str(IEEE_UNICODE);
    }
    if !used.is_empty() {
        out.requires_unicode = true;
        setup.push_str(FONT_SETUP);
    }
    if used.iter().any(|face| face.rtl()) {
        setup.push_str(BIDI_SETUP);
    }
    if used.contains(&Script::Arabic) || used.contains(&Script::Han) {
        let faces = bundled_fallbacks()?;
        let set = FontSet::from_bytes(&faces)?;
        let fonts = set.session()?;
        for (face, ch) in glyphs {
            if fonts
                .shape(face, ch.encode_utf8(&mut [0; 4]), 0, 10., None, &[])
                .is_err()
            {
                uncovered.insert(ch);
            }
        }
        for (script, face, notice, license, declarations) in [
            (
                Script::Arabic,
                0,
                "OFL-Arabic.txt",
                include_bytes!("../../notum-fonts/assets/OFL-Arabic.txt").as_slice(),
                ARABIC_SETUP,
            ),
            (
                Script::Han,
                1,
                "OFL-Han.txt",
                include_bytes!("../../notum-fonts/assets/OFL-Han.txt").as_slice(),
                HAN_SETUP,
            ),
        ] {
            if used.contains(&script) {
                out.files
                    .insert(FALLBACK_NAMES[face].into(), faces[face].to_vec());
                out.files.insert(notice.into(), license.to_vec());
                setup.push_str(declarations);
            }
        }
        out.warnings.push("Compile with XeLaTeX, Tectonic or LuaLaTeX. Keep the supplied fonts and OFL notices alongside the source.".into());
    }
    if used
        .iter()
        .any(|face| matches!(face, Script::Hebrew | Script::Greek | Script::Cyrillic))
    {
        setup.push_str(&format!(
            "\\newfontfamily\\NotumScriptFont{LIBERTINE_FONT}\n"
        ));
        for (script, name) in [(Script::Greek, "Greek"), (Script::Cyrillic, "Cyrillic")] {
            if used.contains(&script) {
                setup.push_str(&format!(
                    r"\DeclareRobustCommand{{\Notum{name}}}[1]{{{{\NotumScriptFont #1}}}}
\AtBeginDocument{{\pdfstringdefDisableCommands{{\def\Notum{name}#1{{#1}}}}}}
"
                ));
            }
        }
        if used.contains(&Script::Hebrew) {
            setup.push_str(HEBREW_SETUP);
        }
        out.warnings.push("Compile with XeLaTeX, Tectonic or LuaLaTeX and the Linux Libertine fonts from your TeX distribution.".into());
    }
    languages(&mut setup, out, options, paper)?;
    if !setup.is_empty() {
        if options.body_only {
            setup = setup.lines().map(|line| format!("% {line}\n")).collect();
        }
        let after_class = out.source.find('\n').map_or(0, |i| i + 1);
        out.source.insert_str(after_class, &setup);
    }
    // Keep diagnostics bounded even for large documents in unsupported scripts.
    for &ch in uncovered.iter().take(8) {
        let location = paper
            .blocks
            .iter()
            .find(|block| block.text.contains(ch) || block.note.contains(ch))
            .and_then(|block| block.line)
            .map(|n| format!("line {n}: "))
            .unwrap_or_default();
        out.warnings.push(format!("{location}Check Unicode font coverage for U+{:04X}. Select a font supporting this character before submission.", ch as u32));
    }
    if uncovered.len() > 8 {
        out.warnings.push(format!(
            "Check Unicode font coverage for {} further distinct characters.",
            uncovered.len() - 8
        ));
    }
    Ok(())
}
