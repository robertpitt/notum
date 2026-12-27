//! Use the verified, redistributable Notum faces only for their own script runs.
use crate::{Options, Project, Result, Template, escape_plain};
use notum_fonts::{FALLBACK_NAMES, FontSet, bundled_fallbacks};
use notum_model::Paper;
use std::collections::BTreeSet;

const ARABIC: usize = 0;
const HAN: usize = 1;

fn script(ch: char) -> Option<usize> {
    match ch {
        '\u{0600}'..='\u{06ff}'
        | '\u{0750}'..='\u{077f}'
        | '\u{0870}'..='\u{08ff}'
        | '\u{fb50}'..='\u{fdff}'
        | '\u{fe70}'..='\u{feff}' => Some(ARABIC),
        '\u{3000}'..='\u{303f}'
        | '\u{3400}'..='\u{4dbf}'
        | '\u{4e00}'..='\u{9fff}'
        | '\u{f900}'..='\u{faff}'
        | '\u{ff01}'..='\u{ff60}' => Some(HAN),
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
        c if "±−∓×÷≤≥≠≈≡∞∂∇∑∫∏∈∉∝⋅∼→←↑↓↔⇒⇔ℏϵϕϖϱϑ".contains(c) => {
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

fn encode(text: &str, bib: bool) -> String {
    if text.is_ascii() {
        return escape_plain(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((pos, ch)) = chars.next() {
        let face = script(ch);
        let math = scientific(ch);
        if face.is_none() && math.is_none() {
            continue;
        }
        out.push_str(&escape_plain(&text[start..pos]));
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
        } else {
            let arabic = face == Some(ARABIC);
            out.push_str(if arabic {
                r"\NotumArabic{"
            } else {
                r"\NotumHan{"
            });
            // Preserve word boundaries and numbers inside a single RTL run.
            // BibTeX author commas are structural, even after Arabic text.
            while let Some(&(i, next)) = chars.peek() {
                if script(next) == face
                    || (arabic && (next.is_ascii_digit() || (!bib && ".,:!?".contains(next))))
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
    out.push_str(&escape_plain(&text[start..]));
    out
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

const ARABIC_SETUP: &str = r"\ifdefined\XeTeXversion
  \newfontfamily\NotumArabicFont[Script=Arabic]{NotumArabic-Regular.ttf}
  \TeXXeTstate=1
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

// IEEEtran selects the legacy ptm family. In TU encoding use the
// Times-compatible face supplied by TeX Live.
const IEEE_UNICODE: &str = r"\usepackage{iftex}
\ifPDFTeX\else
  \usepackage[no-math]{fontspec}
  \setmainfont{texgyretermes}[Extension=.otf,UprightFont=*-regular,
    BoldFont=*-bold,ItalicFont=*-italic,BoldItalicFont=*-bolditalic]
\fi
";

pub(crate) fn prepare(out: &mut Project, options: Options, paper: &Paper) -> Result<()> {
    let mut used = [false; 2];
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
                used[face] = true;
                glyphs.insert((face, ch));
            } else if !matches!(ch, '\u{2000}'..='\u{206f}') {
                uncovered.insert(ch);
            }
        }
    }
    let mut setup = String::new();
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
    if used.contains(&true) {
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
        // Keep the document class's math fonts, including bold operators.
        setup.push_str(FONT_SETUP);
        for (face, notice, license, declarations) in [
            (
                ARABIC,
                "OFL-Arabic.txt",
                include_bytes!("../../notum-fonts/assets/OFL-Arabic.txt").as_slice(),
                ARABIC_SETUP,
            ),
            (
                HAN,
                "OFL-Han.txt",
                include_bytes!("../../notum-fonts/assets/OFL-Han.txt").as_slice(),
                HAN_SETUP,
            ),
        ] {
            if used[face] {
                out.files
                    .insert(FALLBACK_NAMES[face].into(), faces[face].to_vec());
                out.files.insert(notice.into(), license.to_vec());
                setup.push_str(declarations);
            }
        }
        out.warnings.push("Compile with XeLaTeX, Tectonic or LuaLaTeX. Keep the supplied fonts and OFL notices alongside the source.".into());
    }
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
