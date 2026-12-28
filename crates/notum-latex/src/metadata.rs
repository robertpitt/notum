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

/// Each publisher expects the byline sequence in a different position relative
/// to the abstract and title. Preserve the complete name as supplied; splitting
/// it into given and family names would change some names incorrectly.
pub(super) fn publisher_authors(
    tex: &mut String,
    template: Template,
    authors: &[(String, Option<&Author>)],
) -> Result<()> {
    let mut institutions = Vec::new();
    let empty = Author::default();
    for (i, (name, data)) in authors.iter().enumerate() {
        let a = data.unwrap_or(&empty);
        let n = i + 1;
        let address = join(&[&a.department, &a.affiliation, &a.city, &a.country]);
        let email = a.email.as_deref().map(escape);
        let orcid = a.orcid.as_deref().map(escape);
        match template {
            Template::Elsevier => {
                let index = if address.is_empty() {
                    String::new()
                } else {
                    format!("[aff{n}]")
                };
                let marker = if a.corresponding {
                    format!("\\corref{{cor{n}}}")
                } else {
                    String::new()
                };
                writeln!(tex, "\\author{index}{{{name}{marker}}}")?;
                if let Some(mail) = email {
                    writeln!(tex, "\\ead{{{mail}}}")?;
                }
                if let Some(id) = orcid {
                    writeln!(tex, "\\ead[url]{{https://orcid.org/{id}}}")?;
                }
                if a.corresponding {
                    writeln!(tex, "\\cortext[cor{n}]{{Corresponding author.}}")?;
                }
                if !address.is_empty() {
                    // Both the 3.3 and 3.4 class series support this spelling.
                    writeln!(tex, "\\address[aff{n}]{{{address}}}")?;
                }
            }
            Template::Lncs => {
                if i == 0 {
                    tex.push_str("\\author{");
                } else {
                    tex.push_str(" \\and\n");
                }
                tex.push_str(name);
                if authors.len() > 1 {
                    write!(tex, "\\inst{{{n}}}")?;
                }
                if let Some(id) = orcid {
                    write!(tex, "\\orcidID{{{id}}}")?;
                }
                if a.corresponding {
                    tex.push_str("\\thanks{Corresponding author.}");
                }
                let mut institute = address;
                if let Some(mail) = email {
                    if !institute.is_empty() {
                        institute.push_str("\\\\");
                    }
                    write!(institute, "\\email{{{mail}}}")?;
                }
                institutions.push(institute);
            }
            Template::Revtex => {
                writeln!(tex, "\\author{{{name}}}")?;
                if let Some(mail) = email {
                    let note = if a.corresponding {
                        "[Corresponding author: ]"
                    } else {
                        ""
                    };
                    writeln!(tex, "\\email{note}{{{mail}}}")?;
                } else if a.corresponding {
                    tex.push_str("\\thanks{Corresponding author.}\n");
                }
                if let Some(id) = orcid {
                    writeln!(tex, "\\homepage[ORCID: ]{{https://orcid.org/{id}}}")?;
                }
                if address.is_empty() {
                    tex.push_str("\\noaffiliation\n");
                } else {
                    writeln!(tex, "\\affiliation{{{address}}}")?;
                }
            }
            Template::Springer => {
                let star = if a.corresponding { "*" } else { "" };
                let index = if address.is_empty() {
                    String::new()
                } else {
                    format!("[{n}]")
                };
                writeln!(tex, "\\author{star}{index}{{{name}}}")?;
                if let Some(mail) = email {
                    writeln!(tex, "\\email{{{mail}}}")?;
                }
                if let Some(id) = orcid {
                    // sn-jnl does not expose an ORCID command in all revisions.
                    writeln!(tex, "% ORCID for author {n}: {id}")?;
                }
                if !address.is_empty() {
                    let mut parts = Vec::new();
                    for (field, value) in [("orgdiv", &a.department), ("orgname", &a.affiliation)] {
                        if let Some(value) = value {
                            parts.push(format!("\\{field}{{{}}}", escape(value)));
                        }
                    }
                    let mut location = Vec::new();
                    for (field, value) in [("city", &a.city), ("country", &a.country)] {
                        if let Some(value) = value {
                            location.push(format!("\\{field}{{{}}}", escape(value)));
                        }
                    }
                    if !location.is_empty() {
                        parts.push(format!("\\orgaddress{{{}}}", location.join(", ")));
                    }
                    institutions.push(format!("\\affil[{n}]{{{}}}", parts.join(", ")));
                }
            }
            _ => unreachable!(),
        }
    }
    if template == Template::Lncs {
        if authors.is_empty() {
            tex.push_str("\\author{");
        }
        writeln!(tex, "}}\n\\institute{{{}}}", institutions.join(" \\and\n"))?;
    } else if template == Template::Springer {
        for affiliation in institutions {
            writeln!(tex, "{affiliation}")?;
        }
    }
    Ok(())
}

pub(super) fn publisher_title(
    tex: &mut String,
    template: Template,
    title: &str,
    authors: &[(String, Option<&Author>)],
    summary: &str,
    publication: &Publication,
) -> Result<()> {
    let terms: Vec<_> = publication
        .keywords
        .as_deref()
        .into_iter()
        .flat_map(|s| s.split(','))
        .map(|s| escape(s.trim()))
        .collect();
    let lncs = template == Template::Lncs;
    let elsevier = template == Template::Elsevier;
    if elsevier {
        tex.push_str("\\begin{frontmatter}\n");
    }
    writeln!(tex, "\\title{{{title}}}")?;
    if lncs && let Some(short) = &publication.short_title {
        writeln!(tex, "\\titlerunning{{{}}}", escape(short))?;
    }
    publisher_authors(tex, template, authors)?;
    if lncs {
        tex.push_str("\\maketitle\n");
    }
    if template == Template::Springer {
        if !summary.is_empty() {
            writeln!(tex, "\\abstract{{{summary}}}")?;
        }
    } else if !summary.is_empty() || (lncs && !terms.is_empty()) {
        writeln!(tex, "\\begin{{abstract}}\n{summary}")?;
        if lncs && !terms.is_empty() {
            writeln!(tex, "\\keywords{{{}}}", terms.join(" \\and "))?;
        }
        tex.push_str("\\end{abstract}\n");
    }
    if !terms.is_empty() && !lncs {
        if elsevier {
            writeln!(
                tex,
                "\\begin{{keyword}}\n{}\n\\end{{keyword}}",
                terms.join(" \\sep ")
            )?;
        } else {
            writeln!(tex, "\\keywords{{{}}}", terms.join(", "))?;
        }
    }
    if elsevier {
        tex.push_str("\\end{frontmatter}\n");
    } else if !lncs {
        tex.push_str("\\maketitle\n");
    }
    Ok(())
}
