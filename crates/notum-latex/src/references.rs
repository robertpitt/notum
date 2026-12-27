//! Keep citation keys live for BibTeX. Never forward a database's preamble,
//! local file paths or uncited records to a submission.
use crate::{Project, Result, Template};
use biblatex::{Bibliography, Chunk, ChunksExt, ChunksRef, Entry, EntryType};
use notum_layout::Resources;
use notum_model::{Cite, Paper, Sources};
use std::fmt::Write;

fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-.:".contains(&c))
}

pub(crate) fn citation(cite: &Cite, template: Template) -> Result<String> {
    if cite.keys.is_empty() || !cite.keys.iter().all(|key| valid_key(key)) {
        return Err("invalid BibTeX key".into());
    }
    let locator = match &cite.page {
        Some(page) => format!("[p.~{}]", page.parse::<u32>()?),
        None => String::new(),
    };
    let command = match template {
        Template::Ieee | Template::Acm => "cite",
        _ => "citep",
    };
    Ok(format!(r"\{command}{locator}{{{}}}", cite.keys.join(",")))
}

fn cited(paper: &Paper) -> bool {
    paper.blocks.iter().any(|block| !block.cites.is_empty())
}

pub(crate) fn bibliography_preamble(paper: &Paper, template: Template) -> String {
    if !cited(paper) {
        return String::new();
    }
    match template {
        Template::Acm => return String::new(), // acmart already configures natbib.
        Template::Ieee => return "\\usepackage{cite}\n".into(),
        _ => {}
    }
    if paper.style == "apa" {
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
    "\\usepackage[numbers,square,sort&compress]{natbib}\n".into()
}

pub(crate) fn bibliography(paper: &Paper, template: Template) -> String {
    if !cited(paper) {
        return String::new();
    }
    let style = match template {
        Template::Acm => r"\bibliographystyle{ACM-Reference-Format}",
        Template::Ieee => r"\bibliographystyle{IEEEtran}",
        _ if paper.style == "apa" => {
            r"\ifNotumAPA
  \bibliographystyle{apacite}
\else
  \bibliographystyle{plainnat}
\fi"
        }
        _ => r"\bibliographystyle{IEEEtran}",
    };
    format!("{style}\n\\bibliography{{references}}\n")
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
fn field(name: &str, chunks: ChunksRef<'_>) -> Result<String> {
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
                if matches!(name, "author" | "editor") {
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

fn record(key: &str, entry: &Entry, ieee: bool) -> Result<String> {
    let kind = entry.entry_type.to_bibtex();
    if !valid_key(key) || !valid_key(&kind.to_string()) {
        return Err("invalid BibTeX key or type".into());
    }
    // Let the parser convert structured dates. Other fields need custom
    // serialisation so scientific notation, UTF-8 and protected names survive.
    let mut header = Entry::new(key.to_owned(), kind.clone());
    if let Some(date) = entry.get("date") {
        header.set("date", date.to_vec());
    }
    let mut bib = header.to_bibtex_string()?;
    if bib.contains("^^") || bib.contains(r"\\") {
        return Err("unsupported TeX escape in date".into());
    }
    bib.pop(); // close after the remaining fields
    let thesis = matches!(kind, EntryType::PhdThesis | EntryType::MastersThesis);
    for (name, chunks) in &entry.fields {
        if !valid_key(name) {
            return Err("invalid BibTeX field name".into());
        }
        let field_name = match name.as_str() {
            // Cross-references were resolved at parse time. Don't distribute
            // local file paths or links to unused entries.
            "crossref" | "xdata" | "file" | "pdf" | "ids" | "local-url" | "date" => continue,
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
        let value = field(field_name, chunks)?;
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
    template: Template,
) -> Result<()> {
    if !cited(paper) {
        return Ok(());
    }
    let src = match &paper.sources {
        Some(Sources::Inline(source)) => Some(source.as_str()),
        _ => resources.external_bibliography(),
    }
    .ok_or("missing bibliography")?;
    let database = Bibliography::parse(src)?;
    let ieee = template == Template::Ieee || (template != Template::Acm && paper.style != "apa");
    let mut bib = String::new();
    for (key, _) in &resources.references.entries {
        let entry = database
            .get(key)
            .ok_or_else(|| format!("missing BibTeX record {key}"))?;
        let data = record(key, entry, ieee)
            .map_err(|error| format!("bibliography record {key}: {error}"))?;
        bib.push_str(&data);
        bib.push_str("\n\n");
    }
    out.files.insert("references.bib".into(), bib.into_bytes());
    if matches!(template, Template::Ieee | Template::Acm) {
        if paper.style == "apa" {
            out.warnings.push(
                "The conference template uses its own numeric bibliography style in place of APA."
                    .into(),
            );
        }
    } else if paper.style == "apa" {
        out.warnings.push("APA uses apacite (6th edition) when installed. Otherwise the document uses plainnat author-year citations. Check the required edition.".into());
    }
    Ok(())
}
