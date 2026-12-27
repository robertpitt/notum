//! Map authored fields to class conventions without inferring affiliations or rights.
use crate::{Options, Result, Template, escape};
use notum_model::{Author, Publication};
use std::fmt::Write;

fn join(fields: &[&Option<String>]) -> String {
    fields
        .iter()
        .filter_map(|s| s.as_deref().map(escape))
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn venue(p: &Publication) -> String {
    let mut fields: Vec<String> = [&p.conference, &p.date, &p.location]
        .into_iter()
        .filter_map(|s| s.as_deref().map(escape))
        .collect();
    if let Some(doi) = &p.doi {
        fields.push(format!("DOI {}", escape(doi)));
    }
    if let Some(isbn) = &p.isbn {
        fields.push(format!("ISBN {}", escape(isbn)));
    }
    fields.join(", ")
}

pub(super) fn acm_publication(tex: &mut String, p: &Publication) -> Result<()> {
    // acmart supplies sample event and DOI information if the macros are omitted.
    let value = |s: &Option<String>| s.as_deref().map(escape).unwrap_or_default();
    writeln!(
        tex,
        "\n\\acmDOI{{{}}}\n\\acmISBN{{{}}}",
        value(&p.doi),
        value(&p.isbn)
    )?;
    writeln!(
        tex,
        "\\acmConference[]{{{}}}{{{}}}{{{}}}",
        value(&p.conference),
        value(&p.date),
        value(&p.location)
    )?;
    tex.push_str(
        "% Draft only. Replace the following settings with ACM publication details and rights.\n\
         \\acmBooktitle{}\n\\setcopyright{none}\n\\settopmatter{printacmref=false}\n\
         \\renewcommand{\\footnotetextcopyrightpermission}[1]{}\n",
    );
    Ok(())
}

pub(super) fn keywords(tex: &mut String, p: &Publication, options: Options) -> Result<()> {
    if let Some(text) = &p.keywords {
        let terms = escape(text);
        match options.template {
            Template::Acm if !options.body_only => writeln!(tex, "\\keywords{{{terms}}}")?,
            Template::Ieee => writeln!(
                tex,
                "\n\\begin{{IEEEkeywords}}\n{terms}\n\\end{{IEEEkeywords}}"
            )?,
            _ => writeln!(tex, "\n\\noindent\\textbf{{Keywords}} {terms}\\par")?,
        }
    }
    Ok(())
}

fn acm_author(name: &str, fields: Option<&Author>) -> Result<String> {
    let mut result = format!("\\author{{{name}}}\n");
    let Some(a) = fields else {
        result.push_str("% Add this author's affiliation and email here.\n");
        return Ok(result);
    };
    if a.corresponding {
        result.push_str("\\authornote{Corresponding author.}\n");
    }
    if let Some(id) = &a.orcid {
        writeln!(result, "\\orcid{{{}}}", escape(id))?;
    }
    let location = [
        ("department", &a.department),
        ("institution", &a.affiliation),
        ("city", &a.city),
        ("country", &a.country),
    ];
    if location.iter().any(|(_, s)| s.is_some()) {
        result.push_str("\\affiliation{%\n");
        for (field, text) in location {
            if let Some(value) = text {
                writeln!(result, "  \\{field}{{{}}}", escape(value))?;
            }
        }
        // The class requires the country command even in incomplete drafts.
        if a.country.is_none() {
            result.push_str("  \\country{} % Supply country before submission.\n");
        }
        result.push_str("}\n");
    }
    if let Some(email) = &a.email {
        writeln!(result, "\\email{{{}}}", escape(email))?;
    }
    Ok(result)
}

/// The body-only path has no title macros, so it uses a regular text byline.
pub(super) fn author(
    name: &str,
    fields: Option<&Author>,
    class: Option<Template>,
) -> Result<String> {
    if class == Some(Template::Acm) {
        return acm_author(name, fields);
    }
    let mut lines = Vec::new();
    if let Some(a) = fields {
        lines.extend(
            [&a.department, &a.affiliation]
                .into_iter()
                .filter_map(|v| v.as_deref().map(escape)),
        );
        if a.city.is_some() || a.country.is_some() {
            lines.push(join(&[&a.city, &a.country]));
        }
        if let Some(email) = &a.email {
            lines.push(escape(email));
        }
        if let Some(id) = &a.orcid {
            let id = escape(id);
            lines.push(format!("\\href{{https://orcid.org/{id}}}{{ORCID {id}}}"));
        }
        if a.corresponding {
            lines.push("Corresponding author".into());
        }
    }
    let mut result = if class == Some(Template::Ieee) {
        format!("\\IEEEauthorblockN{{{name}}}")
    } else {
        name.to_owned()
    };
    if !lines.is_empty() {
        match class {
            Some(Template::Ieee) => {
                write!(result, "\n\\IEEEauthorblockA{{{}}}", lines.join(" \\\\ "))?
            }
            Some(_) => write!(result, "\\thanks{{{}}}", lines.join(", "))?,
            None => write!(result, "\\par{{\\small {}}}", lines.join(", "))?,
        }
    }
    Ok(result)
}
