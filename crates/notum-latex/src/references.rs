//! Keep citation keys live for BibTeX. Never forward a database's preamble,
//! local file paths or uncited records to a submission.
use crate::{Project, Result, Settings, Template};
use biblatex::{Bibliography as Database, Chunk, ChunksExt, ChunksRef, Entry, EntryType};
use notum_layout::Resources;
use notum_model::{Cite, Paper, Sources};
use std::fmt::Write;

/// Styles are names resolved by the TeX installation, never arbitrary TeX options or paths.
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub enum Bibliography {
    /// Follow the publisher class, then the manuscript citation style.
    #[default]
    Auto,
    /// A BibTeX style, without the .bst suffix.
    Bibtex(String),
    /// A BibLaTeX style, using Biber.
    Biblatex(String),
}

impl Bibliography {
    pub fn biblatex(&self) -> bool {
        matches!(self, Self::Biblatex(_))
    }

    pub fn validate(&self) -> Result<()> {
        let style = match self {
            Self::Auto => return Ok(()),
            Self::Bibtex(style) | Self::Biblatex(style) => style,
        };
        if style.len() > 64
            || !style.starts_with(|c: char| c.is_ascii_alphanumeric())
            || !style
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        {
            return Err(
                "expected a bibliography style name without path, extension or options".into(),
            );
        }
        Ok(())
    }
}

fn publisher(template: Template) -> bool {
    !matches!(
        template,
        Template::Article | Template::Report | Template::Book | Template::Thesis
    )
}

fn bibtex_style<'a>(paper: &Paper, settings: &'a Settings) -> &'a str {
    match settings.template {
        Template::Acm => "ACM-Reference-Format",
        Template::Ieee => "IEEEtran",
        Template::Lncs => "splncs04",
        Template::Elsevier => "elsarticle-num",
        // The classes select the style using their document options.
        Template::Revtex | Template::Springer => "",
        _ => match &settings.bibliography {
            Bibliography::Bibtex(style) => style,
            _ if paper.style == "apa" => "apacite",
            _ => "IEEEtran",
        },
    }
}

fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-.:".contains(&c))
}

pub(crate) fn citation(cite: &Cite, settings: &Settings) -> Result<String> {
    if cite.keys.is_empty() || !cite.keys.iter().all(|key| valid_key(key)) {
        return Err("invalid BibTeX key".into());
    }
    let locator = match &cite.page {
        // BibLaTeX localises the page prefix from the surrounding language.
        Some(page) if settings.bibliography.biblatex() => format!("[{}]", page.parse::<u32>()?),
        Some(page) => format!("[p.~{}]", page.parse::<u32>()?),
        None => String::new(),
    };
    let command = if settings.bibliography.biblatex() {
        "parencite"
    } else if publisher(settings.template) {
        "cite"
    } else {
        "citep"
    };
    Ok(format!(r"\{command}{locator}{{{}}}", cite.keys.join(",")))
}

fn cited(paper: &Paper, settings: &Settings) -> bool {
    paper
        .blocks
        .iter()
        .any(|block| (!settings.anonymous || block.kind != "byline") && !block.cites.is_empty())
}

pub(crate) fn bibliography_preamble(paper: &Paper, settings: &Settings) -> String {
    if !cited(paper, settings) {
        return String::new();
    }
    if let Bibliography::Biblatex(style) = &settings.bibliography {
        return format!(
            "\\usepackage[backend=biber,style={style}]{{biblatex}}\n\\addbibresource{{references.bib}}\n"
        );
    }
    if settings.template == Template::Ieee {
        return "\\usepackage{cite}\n".into();
    }
    if publisher(settings.template) {
        return String::new();
    }
    let style = bibtex_style(paper, settings);
    if style == "apacite" && settings.bibliography == Bibliography::Auto {
        // TeX Live uses separate search paths for .sty and .bst files.
        // Let BibTeX locate the style shipped with the apacite package.
        return r"\newif\ifNotumAPA
\IfFileExists{apacite.sty}{\NotumAPAtrue}{}
\ifNotumAPA
  \usepackage[natbibapa]{apacite}
\else
  \usepackage[authoryear,round]{natbib}
  \PackageWarningNoLine{notum}{apacite unavailable. Using plainnat author-year references}
\fi
"
        .into();
    }
    match style {
        "apacite" => "\\usepackage[natbibapa]{apacite}\n",
        "plainnat" | "abbrvnat" | "unsrtnat" | "apalike" | "agsm" | "chicago" => {
            "\\usepackage[authoryear,round]{natbib}\n"
        }
        _ => "\\usepackage[numbers,square,sort&compress]{natbib}\n",
    }
    .into()
}

pub(crate) fn bibliography(paper: &Paper, settings: &Settings) -> String {
    if !cited(paper, settings) {
        return String::new();
    }
    if settings.bibliography.biblatex() {
        return r"\printbibliography".into();
    }
    let style = bibtex_style(paper, settings);
    let setup = match style {
        "" => String::new(),
        "apacite" if settings.bibliography == Bibliography::Auto => r"\ifNotumAPA
  \bibliographystyle{apacite}
\else
  \bibliographystyle{plainnat}
\fi
"
        .into(),
        _ => format!("\\bibliographystyle{{{style}}}\n"),
    };
    format!("{setup}\\bibliography{{references}}\n")
}

// Traditional BibTeX takes the first byte of a given name, which corrupts
// UTF-8 initials. A brace group starting with a command is one BibTeX letter.
fn protect_initials(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut initial = true;
    for ch in text.chars() {
        if initial && !ch.is_ascii() && ch <= '\u{024f}' && ch.is_alphabetic() {
            out.push_str(r"{\relax ");
            out.push(ch);
            out.push('}');
        } else {
            out.push(ch);
        }
        initial = ch.is_whitespace() || matches!(ch, '-' | ',' | '~');
    }
    out
}

// Author text never becomes an arbitrary command. Preserve explicit case
// protection and route math through the same validated tree as the manuscript.
fn field(name: &str, chunks: ChunksRef<'_>, biber: bool) -> Result<String> {
    if matches!(name, "url" | "doi" | "uri" | "urlraw") {
        let value = chunks.format_verbatim();
        if value.contains(['\\', '{', '}', '^']) || value.chars().any(char::is_control) {
            return Err(format!("invalid {name} in bibliography").into());
        }
        if name != "doi" && !value.starts_with("https://") && !value.starts_with("http://") {
            return Err(format!("expected an HTTP or HTTPS bibliography {name}").into());
        }
        return Ok(value);
    }
    let mut text = String::new();
    for chunk in chunks {
        match &chunk.v {
            Chunk::Normal(value) | Chunk::Verbatim(value) => {
                if value.contains('\\') || value.contains("^^") {
                    return Err(format!("unsupported TeX escape in {name}").into());
                }
                let mut encoded = crate::fonts::bib_text(value);
                if !biber && matches!(name, "author" | "editor") {
                    encoded = protect_initials(&encoded);
                } else if name == "pages" {
                    encoded = encoded.replace('–', "--");
                }
                if matches!(chunk.v, Chunk::Verbatim(_)) {
                    write!(text, "{{{encoded}}}")?;
                } else {
                    text.push_str(&encoded);
                }
            }
            Chunk::Math(body) => {
                let tree = notum_math_syntax::inline_tree(body, "1", false)?;
                let formula = crate::math::render(&tree)?;
                write!(text, "{{${formula}$}}")?;
            }
        }
    }
    Ok(text)
}

fn record(key: &str, entry: &Entry, ieee: bool, biber: bool) -> Result<String> {
    let kind = if biber {
        entry.entry_type.to_biblatex()
    } else {
        entry.entry_type.to_bibtex()
    };
    if !valid_key(key) || !valid_key(&kind.to_string()) {
        return Err("invalid BibTeX key or type".into());
    }
    // Let the parser convert structured dates. Other fields need custom
    // serialisation so scientific notation, UTF-8 and protected names survive.
    let mut header = Entry::new(key.to_owned(), kind.clone());
    if !biber && let Some(date) = entry.get("date") {
        header.set("date", date.to_vec());
    }
    let mut bib = if biber {
        header.to_biblatex_string()
    } else {
        header.to_bibtex_string()?
    };
    if bib.contains("^^") || bib.contains(r"\\") {
        return Err("unsupported TeX escape in date".into());
    }
    bib.pop(); // close after the remaining fields
    if biber && entry.get("type").is_none() {
        let degree = match entry.entry_type {
            EntryType::PhdThesis => Some("phdthesis"),
            EntryType::MastersThesis => Some("mathesis"),
            EntryType::TechReport => Some("techreport"),
            _ => None,
        };
        if let Some(degree) = degree {
            writeln!(bib, "type = {{{degree}}},")?;
        }
    }
    let thesis = matches!(kind, EntryType::PhdThesis | EntryType::MastersThesis);
    for (name, chunks) in &entry.fields {
        if !valid_key(name) {
            return Err("invalid BibTeX field name".into());
        }
        let field_name = match name.as_str() {
            // Cross-references were resolved at parse time. Don't distribute
            // local file paths or links to unused entries.
            "crossref" | "xref" | "xdata" | "file" | "pdf" | "ids" | "local-url" | "execute"
            | "options" | "related" | "entryset" | "groups" => continue,
            "journal" if biber => "journaltitle",
            "address" if biber => "location",
            "school" if biber => "institution",
            k if biber => k,
            "date" => continue,
            "journaltitle" => "journal",
            "location" => "address",
            "institution" if thesis => "school",
            k => k,
        };
        if field_name != name && entry.get(field_name).is_some() {
            continue;
        }
        if matches!(field_name, "year" | "month" | "day")
            && bib.contains(&format!("\n{field_name} = "))
        {
            continue;
        }
        let value = field(field_name, chunks, biber)?;
        writeln!(bib, "{field_name} = {{{value}}},")?;
        // IEEEtran.bst prints URL but ignores DOI. Preserve the original DOI
        // for reuse while making it reachable in the assembled paper.
        if ieee
            && field_name == "doi"
            && !entry.fields.contains_key("url")
            && value.starts_with("10.")
        {
            writeln!(bib, "url = {{https://doi.org/{value}}},")?;
        }
    }
    bib.push('}');
    Ok(bib)
}

pub(crate) fn collect(
    paper: &Paper,
    resources: &Resources,
    out: &mut Project,
    settings: &Settings,
) -> Result<()> {
    settings.bibliography.validate()?;
    let style = bibtex_style(paper, settings);
    if publisher(settings.template)
        && !matches!(&settings.bibliography, Bibliography::Auto)
        && !matches!(&settings.bibliography, Bibliography::Bibtex(name) if name == style)
    {
        return Err(format!("the {} class supplies its own bibliography style. Use the automatic setting or a standard template",settings.template.name()).into());
    }
    if !cited(paper, settings) {
        return Ok(());
    }
    let src = match &paper.sources {
        Some(Sources::Inline(source)) => Some(source.as_str()),
        _ => resources.external_bibliography(),
    }
    .ok_or("missing bibliography")?;
    let database = Database::parse(src)?;
    out.biber = settings.bibliography.biblatex();
    let ieee = !out.biber && style == "IEEEtran";
    let mut bib = String::new();
    for (key, _) in &resources.references.entries {
        if settings.anonymous && !out.cited_keys.contains_key(key) {
            continue;
        }
        let entry = database
            .get(key)
            .ok_or_else(|| format!("missing BibTeX record {key}"))?;
        let data = record(key, entry, ieee, out.biber)
            .map_err(|error| format!("bibliography record {key}: {error}"))?;
        bib.push_str(&data);
        bib.push_str("\n\n");
    }
    out.files.insert("references.bib".into(), bib.into_bytes());
    if out.biber {
        out.warnings
            .push("Use Biber for references. Run LaTeX, Biber, then LaTeX twice.".into());
    } else if publisher(settings.template) {
        if paper.style == "apa" {
            out.warnings.push(
                if settings.template.conference() {
                    "The conference template uses its own numeric bibliography style in place of APA."
                } else {
                    "The publisher template uses its own numeric bibliography style in place of APA."
                }.into(),
            );
        }
    } else if paper.style == "apa" && settings.bibliography == Bibliography::Auto {
        out.warnings.push("APA uses apacite (6th edition) when installed. Otherwise the document uses plainnat author-year citations. Check the required edition.".into());
    }
    Ok(())
}
