//! Write the logical manuscript. Leave counters, line breaking and floats to LaTeX.
mod statements;

use crate::{Project, Result, Settings, Template, escape, math};
use notum_model::{Block, Float, InlineKind, Paper};
use statements::Statements;
use std::{collections::BTreeMap, fmt::Write};

fn journal(t: Template) -> bool {
    matches!(
        t,
        Template::Elsevier | Template::Lncs | Template::Revtex | Template::Springer
    )
}

fn has_chapters(t: Template) -> bool {
    matches!(t, Template::Report | Template::Book | Template::Thesis)
}

fn two_columns(t: Template) -> bool {
    t.conference() || t == Template::Revtex
}

fn minipages(t: Template) -> bool {
    // The caption package behind subcaption replaces these classes' formatting.
    matches!(t, Template::Ieee | Template::Revtex)
}

pub(super) fn placement(policy: Float, wide: bool) -> &'static str {
    match (policy, wide) {
        (Float::Auto, false) => "htbp",
        (Float::Here, false) => "!ht",
        (Float::Here | Float::Top, _) => "!t",
        (Float::Next, _) => "p",
        (Float::Auto, true) => "tp",
    }
}

fn start_figure(tex: &mut String, b: &Block, wide: bool) -> Result<()> {
    let env = if wide { "figure*" } else { "figure" };
    writeln!(
        tex,
        "\n\\begin{{{env}}}[{}]\n\\centering",
        placement(b.float, wide)
    )?;
    Ok(())
}

fn end_figure(tex: &mut String, wide: bool) {
    tex.push_str(if wide {
        "\\end{figure*}\n"
    } else {
        "\\end{figure}\n"
    });
}

fn thesis_sections(tex: &mut String, settings: &Settings) -> Result<()> {
    if settings.anonymous {
        return Ok(());
    }
    for (heading, value) in [
        ("Declaration", &settings.declaration),
        ("Acknowledgements", &settings.acknowledgements),
    ] {
        if let Some(text) = value {
            writeln!(
                tex,
                "\n\\chapter*{{{heading}}}\n\\addcontentsline{{toc}}{{chapter}}{{{heading}}}"
            )?;
            for paragraph in text.split("\n\n") {
                writeln!(tex, "{}\\par", escape(paragraph.trim()))?;
            }
        }
    }
    Ok(())
}

// Only the 2020/11/20 release of elsarticle was verified with this fix.
// Keep the publisher's title page style, including its preprint line and date.
const ELSEVIER_PREAMBLE: &str = r"% elsarticle 3.3 appends a space after the full-width title footer box.
\makeatletter
\@ifclasslater{elsarticle}{2020/11/20}{%
  \@ifclasslater{elsarticle}{2020/11/21}{}{%
    \let\notum@pprintTitle\ps@pprintTitle
    \def\ps@pprintTitle{%
      \notum@pprintTitle
      \let\notum@footer\@oddfoot
      \def\@oddfoot{\notum@footer\unskip}%
      \let\@evenfoot\@oddfoot}%
  }%
}{}
\makeatother
\pdfstringdefDisableCommands{\def\corref#1{}}
";

// hyperxmp replays \addresses for contact metadata. In both acmart 1.83 and
// 2.03 this can typeset another footnote mark in a zero-width column. Match
// the replay itself and keep the change local to its scratch box.
const ACM_AFTER_TITLE: &str = r"% Skip duplicate author note marks only inside hyperxmp's address scan.
\makeatletter
\@ifundefined{hyxmp@parse@acmart}{}{%
  \patchcmd{\hyxmp@parse@acmart}{\hbox{\addresses}}%
    {\hbox{\let\@authornotemark\relax\addresses}}{}{}%
}
\makeatother
";

fn preamble(
    paper: &Paper,
    out: &mut Project,
    settings: &Settings,
    statements: &Statements<'_>,
) -> Result<String> {
    let options = settings.options;
    let mut tex = String::new();
    let template = options.template;
    let ieee = template == Template::Ieee;
    let acm = template == Template::Acm;
    let conference = two_columns(template);
    let article = !has_chapters(template);
    let has = |kind: &str| paper.blocks.iter().any(|b| b.kind == kind);
    let mut packages = String::new();
    if template == Template::Springer // sn-jnl calls \allowdisplaybreaks at begin-document
        || has("equation")
        || paper
            .blocks
            .iter()
            .any(|b| !b.math.is_empty() || b.table.is_some())
    {
        packages.push_str(if acm {
            "\\usepackage{mathtools}\n"
        } else {
            "\\usepackage{mathtools,amssymb}\n"
        });
    }
    if !ieee && !acm && template != Template::Lncs && (has("theorem") || has("proof")) {
        packages.push_str("\\usepackage{amsthm}\n");
    }
    if !acm && has("figure") {
        packages.push_str("\\usepackage{graphicx}\n");
    }
    if !minipages(template) && has("panel") {
        packages.push_str("\\usepackage{subcaption}\n");
    }
    crate::tables::packages(&mut packages, paper, conference);
    if paper
        .blocks
        .iter()
        .filter_map(|b| b.display_tree.as_ref())
        .any(|tree| math::needs_fit(tree, conference))
    {
        if !acm && !has("figure") {
            packages.push_str("\\usepackage{graphicx}\n");
        }
        packages.push_str(math::FIT_PREAMBLE);
    }
    packages.push_str(&crate::bibliography_preamble(paper, settings));
    // A report resets the page number after its title page. Generate unique
    // link destinations even when the same page number occurs twice.
    if matches!(template, Template::Report | Template::Thesis) {
        packages.push_str("\\usepackage[hidelinks,hypertexnames=false]{hyperref}\n");
    } else if !acm && template != Template::Springer {
        packages.push_str("\\usepackage[hidelinks]{hyperref}\n");
    }
    statements.packages(&mut packages, template)?;
    if options.body_only {
        tex.push_str("% Add the following to the enclosing document's preamble as needed.\n");
        for line in packages.lines() {
            writeln!(tex, "% {line}")?;
        }
    } else {
        match template {
            Template::Ieee => tex.push_str("\\documentclass[conference]{IEEEtran}\n"),
            Template::Acm if settings.anonymous => {
                tex.push_str("\\documentclass[sigconf,anonymous,review]{acmart}\n")
            }
            Template::Acm => tex.push_str("\\documentclass[sigconf]{acmart}\n"),
            Template::Elsevier => tex.push_str("\\documentclass[preprint,12pt]{elsarticle}\n"),
            Template::Lncs => tex.push_str("\\documentclass[runningheads]{llncs}\n"),
            Template::Revtex => {
                tex.push_str("\\documentclass[aps,prl,reprint,amsmath,amssymb]{revtex4-2}\n")
            }
            Template::Springer => {
                tex.push_str("\\documentclass[pdflatex,sn-mathphys-num]{sn-jnl}\n");
                if settings.template_assets.is_none() {
                    out.warnings.push("Supply sn-jnl.cls and sn-mathphys-num.bst from the Springer Nature template alongside the exported source.".into());
                }
            }
            Template::Thesis => tex.push_str("\\documentclass[oneside,openany]{book}\n"),
            _ => writeln!(tex, "\\documentclass{{{}}}", template.name())?,
        }
        tex.push_str(&packages);
        if template == Template::Elsevier {
            tex.push_str(ELSEVIER_PREAMBLE);
        }
    }
    if article && has("chapter") {
        out.warnings.push(
            "This class uses sections for chapters. Select report or book for chapter headings."
                .into(),
        );
    }
    if !options.body_only
        && has("subsubsection")
        && (!article || has("chapter") || has("appendix") || template == Template::Lncs)
    {
        // Keep referenced headings numbered even after the article fallback adds a level.
        tex.push_str("\\setcounter{secnumdepth}{4}\n");
    }
    if paper.columns > 1
        || !paper.column_regions.is_empty()
        || paper
            .blocks
            .iter()
            .any(|b| b.container.is_some() || b.bleed.is_some() || b.page_change.is_some())
    {
        out.warnings.push("LaTeX reflows the manuscript in reading order. Page geometry, columns and grids follow the document class.".into());
    }
    Ok(tex)
}

pub(crate) fn write(paper: &Paper, out: &mut Project, settings: &Settings) -> Result<String> {
    let options = settings.options;
    let statements = Statements::new(paper);
    let mut tex = preamble(paper, out, settings, &statements)?;
    let notation = crate::notation::Notation::prepare(paper, settings, &mut tex)?;
    let template = options.template;
    let ieee = template == Template::Ieee;
    let acm = template == Template::Acm;
    let conference = two_columns(template);
    let article = !has_chapters(template);
    // A section-only manuscript in the book class would otherwise start
    // at section 0.1. Keep the authored hierarchy below each appendix.
    let promote = template == Template::Thesis && !paper.blocks.iter().any(|b| b.kind == "chapter");
    let doc = Document {
        notation,
        blocks: &paper.blocks,
        template,
        settings,
        statements,
        thesis_chapters: paper
            .blocks
            .iter()
            .take_while(|b| promote && b.kind != "appendix")
            .filter(|b| b.kind == "section")
            .map(|b| b.id.as_str())
            .collect(),
        by_id: paper.blocks.iter().map(|b| (b.id.as_str(), b)).collect(),
    };
    let front = paper
        .blocks
        .iter()
        .take_while(|b| matches!(b.kind.as_str(), "title" | "byline" | "abstract"))
        .count();
    let title = doc.frontmatter(&mut tex, paper, out, front)?;
    let make_title =
        !options.body_only && (title.is_some() || template.conference() || journal(template));
    let mut lists = Vec::new();
    let mut appendix = false;
    let mut equations = 0;
    let mut chapter = false;
    let mut continued_tables = false;
    let mut line = tex.lines().count() + 1;
    for (i, b) in paper.blocks.iter().enumerate() {
        if i == front && options.body_only && template == Template::Thesis {
            let pos = tex.len();
            thesis_sections(&mut tex, settings)?;
            line += tex[pos..].lines().count();
        }
        let start = tex.len();
        let next = paper.blocks.get(i + 1);
        let id = &b.id;
        let kind = b.kind.as_str();
        if !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-.:".contains(&c))
        {
            return Err(format!("line {}: invalid LaTeX label", b.line.unwrap_or_default()).into());
        }
        let panel = b.container.as_ref().filter(|c| c.panel);
        if let Some(c) = panel {
            if c.first == i {
                start_figure(&mut tex, b, c.span && conference)?;
            }
            if let Some(col) = c.column
                && (c.first == i
                    || paper.blocks[i - 1]
                        .container
                        .as_ref()
                        .and_then(|prev| prev.column)
                        != Some(col))
            {
                let env = if minipages(template) {
                    "minipage"
                } else {
                    "subfigure"
                };
                writeln!(
                    tex,
                    "\\begin{{{env}}}[t]{{{:.4}\\linewidth}}\n\\centering",
                    c.widths[col] * 0.95
                )?;
            }
        }
        if settings.anonymous && kind == "byline" {
            continue;
        }
        if kind == "abstract"
            && i < front
            && !options.body_only
            && (acm || journal(template) || template == Template::Thesis)
        {
            // The title section has already emitted this abstract in class order.
            continue;
        }
        let text = doc.prose(b)?;
        match kind {
            "title" if make_title && title.is_some_and(|t| t.node == b.node) => {
                if b.authored_label.is_some() {
                    writeln!(tex, "\\phantomsection\\label{{{id}}}")?;
                }
            }
            "byline" if make_title => {}
            "title" => {
                writeln!(tex, "\n\\section*{{{text}}}\\phantomsection\\label{{{id}}}")?;
                let venue = crate::metadata::venue(&paper.publication);
                if !settings.anonymous && !venue.is_empty() {
                    writeln!(tex, "\\noindent {venue}\\par")?;
                }
                if paper.publication.keywords.is_some()
                    && title.is_some_and(|t| t.node == b.node)
                    && !paper.blocks.iter().any(|b| b.kind == "abstract")
                {
                    crate::metadata::keywords(&mut tex, &paper.publication, options)?;
                }
            }
            "byline" => {
                let name = crate::metadata::author(&text, b.author.as_deref(), None)?;
                writeln!(tex, "\n\\begin{{center}}{name}\\end{{center}}")?;
            }
            "abstract" => {
                match template {
                    Template::Book | Template::Thesis => {
                        writeln!(tex, "\n\\chapter*{{Abstract}}\n{text}")?
                    }
                    Template::Acm | Template::Elsevier | Template::Revtex | Template::Springer => {
                        writeln!(tex, "\n\\section*{{Abstract}}\n{text}")?
                    }
                    _ => writeln!(tex, "\n\\begin{{abstract}}\n{text}\n\\end{{abstract}}")?,
                }
                if next.is_none_or(|n| n.kind != "abstract") {
                    crate::metadata::keywords(&mut tex, &paper.publication, options)?;
                }
            }
            "chapter" | "appendix" | "section" | "subsection" | "subsubsection" => {
                if kind == "appendix" && !appendix {
                    tex.push_str(if ieee {
                        "\n\\appendices\n"
                    } else {
                        "\n\\appendix\n"
                    });
                    appendix = true;
                }
                let command = match kind {
                    "chapter" | "appendix" => {
                        chapter = true;
                        if article { "section" } else { "chapter" }
                    }
                    "section" if chapter && article => "subsection",
                    "subsection" if chapter && article => "subsubsection",
                    "subsubsection" if chapter && article => "paragraph",
                    "section" if promote && !appendix => "chapter",
                    "subsection" if promote && !appendix => "section",
                    "subsubsection" if promote && !appendix => "subsection",
                    _ => kind,
                };
                writeln!(tex, "\n\\{command}{{{text}}}\\label{{{id}}}")?;
            }
            "p" => {
                let text = crate::fonts::paragraph(
                    text,
                    b,
                    settings.language.as_deref().or(paper.language.as_deref()),
                );
                let code = crate::typography::inline_code(b, options);
                if code {
                    tex.push('\n');
                    tex.push_str(crate::typography::CODE_PARAGRAPH);
                }
                write!(tex, "\n{}{text}", escape(&b.prefix))?;
                if let Some(note) = next.filter(|n| n.kind == "footnote" && !n.inline_note) {
                    write!(tex, "\\footnote{{{}}}", doc.prose(note)?)?;
                }
                if b.outline_level.is_some()
                    && let Some(target) = b.inlines.iter().find_map(|r| match &r.kind {
                        InlineKind::Reference { target, .. } => Some(target),
                        _ => None,
                    })
                {
                    write!(tex, "\\dotfill\\pageref{{{target}}}")?;
                }
                if code {
                    tex.push_str("\\par}");
                }
                tex.push('\n');
            }
            "footnote" | "columnbreak" => {}
            "margin" => writeln!(tex, "\\marginpar{{{text}}}")?,
            "pagebreak" => tex.push_str("\n\\clearpage\n"),
            "ordered-item" | "unordered-item" => {
                let item = b.item.as_ref().ok_or("list item lacks metadata")?;
                if item.index == 1 {
                    let env = if item.ordered { "enumerate" } else { "itemize" };
                    let depth = lists.iter().filter(|&&name| name == env).count();
                    if depth >= 4 || lists.len() >= 6 {
                        return Err(format!(
                            "line {}: list exceeds LaTeX nesting limits",
                            b.line.unwrap_or_default()
                        )
                        .into());
                    }
                    writeln!(tex, "\\begin{{{env}}}")?;
                    if item.ordered && item.start != 1 {
                        writeln!(
                            tex,
                            "\\setcounter{{enum{}}}{{{}}}",
                            ["i", "ii", "iii", "iv"][depth],
                            item.start - 1
                        )?;
                    }
                    lists.push(env);
                }
                // A literal leading '[' would otherwise become an optional item label.
                writeln!(tex, "  \\item {{{text}}}")?;
                let keep = next
                    .and_then(|n| n.item.as_ref())
                    .filter(|n| n.group == item.group)
                    .map_or(0, |n| usize::from(n.depth) + usize::from(n.index != 1));
                while lists.len() > keep {
                    writeln!(tex, "\\end{{{}}}", lists.pop().unwrap())?;
                }
            }
            "theorem" => doc.statements.write(&mut tex, b, &text)?,
            "proof" if ieee => writeln!(
                tex,
                "\n\\begin{{IEEEproof}}[{}]\\phantomsection\\label{{{id}}}\n{text}\n\\end{{IEEEproof}}",
                escape(b.prefix.trim_end_matches(['.', ' ']))
            )?,
            "proof" => {
                let title = b.prefix.trim_end_matches(['.', ' ']);
                // LNCS prefixes the optional proof argument with its own name.
                let title = if template == Template::Lncs {
                    title.strip_prefix("Proof ").unwrap_or(title)
                } else {
                    title
                };
                writeln!(
                    tex,
                    "\n\\begin{{proof}}[{}]\\phantomsection\\label{{{id}}}\n{text}\n\\end{{proof}}",
                    escape(title)
                )?;
            }
            "equation" => {
                let tree = b.display_tree.as_ref().ok_or("missing display equation")?;
                let wide = template == Template::Revtex && b.span_all;
                let body = math::display(tree, conference && !wide).map_err(|e| at(b, e))?;
                let body = doc.notation.select(tree, body);
                if wide {
                    tex.push_str("\n\\begin{widetext}\n");
                }
                if b.note.is_empty() {
                    writeln!(tex, "\n\\begin{{equation*}}\n  {body}\n\\end{{equation*}}")?;
                } else {
                    equations += 1;
                    let star = tree.root().attribute("data-tag-star") == Some("true");
                    let tagged = tree.root().attribute("data-tag").is_some()
                        || b.note != format!("({equations})");
                    if tagged {
                        // amsmath suppresses the automatic counter step for tagged displays.
                        tex.push_str("\n\\stepcounter{equation}\n");
                    }
                    // Using equation* for explicit tags avoids a second hyperref
                    // anchor at the next automatic equation number.
                    let env = if tagged { "equation*" } else { "equation" };
                    writeln!(tex, "\\begin{{{env}}}\n  {body}")?;
                    if tagged {
                        if star {
                            writeln!(tex, "  \\tag*{{{}}}", escape(&b.note))?;
                        } else {
                            let value = b
                                .note
                                .strip_prefix('(')
                                .and_then(|s| s.strip_suffix(')'))
                                .ok_or_else(|| at(b, "invalid equation tag".into()))?;
                            writeln!(tex, "  \\tag{{{}}}", escape(value))?;
                        }
                    }
                    writeln!(tex, "  \\label{{{id}}}\n\\end{{{env}}}")?;
                }
                if wide {
                    tex.push_str("\\end{widetext}\n");
                }
            }
            "code" => crate::typography::code(&mut tex, &b.text, conference)?,
            "panel" => {
                caption(&mut tex, b, &text, false)?;
                end_figure(&mut tex, conference && panel.is_some_and(|c| c.span));
            }
            "subcaption" | "figure" => {
                if panel.is_none() {
                    start_figure(&mut tex, b, conference && b.span_all)?;
                }
                if kind == "figure" {
                    let path = crate::figure_name(i, out)
                        .ok_or_else(|| format!("missing figure for {id}"))?;
                    let width = b
                        .image
                        .as_ref()
                        .map(|f| f.1)
                        .or_else(|| b.artwork.as_ref().map(|a| a.width))
                        .or_else(|| b.graph.as_ref().map(|g| g.width))
                        .or_else(|| b.chart.as_ref().map(|c| c.width))
                        .unwrap_or(1.);
                    if let Some(alt) = &b.alt
                        && !acm
                    {
                        writeln!(
                            tex,
                            "% Alt text: {}",
                            escape(&alt.replace(['\n', '\r'], " "))
                        )?;
                    }
                    let align = match b.graphic_align {
                        Some(0.) => Some("l"),
                        Some(1.) => Some("r"),
                        _ => None,
                    };
                    let height = if let Some(pt) = b.max_height_pt {
                        // Keep the class page limit even for very tall artwork.
                        format!(
                            "{{\\ifdim {pt:.3}bp<0.8\\textheight {pt:.3}bp\\else 0.8\\textheight\\fi}}"
                        )
                    } else {
                        "0.8\\textheight".to_owned()
                    };
                    if let Some(align) = align {
                        write!(tex, "\\makebox[\\linewidth][{align}]{{")?;
                    }
                    write!(
                        tex,
                        "\\includegraphics[width={width}\\linewidth,height={height},keepaspectratio]{{{path}}}"
                    )?;
                    if align.is_some() {
                        tex.push('}');
                    }
                    tex.push('\n');
                }
                if minipages(template) && panel.is_some() {
                    writeln!(
                        tex,
                        "\\par\\phantomsection\\label{{{id}}}{}{text}",
                        escape(&b.prefix)
                    )?;
                    if !b.note.is_empty() {
                        writeln!(tex, "\\par{{\\small {}}}", escape(&b.note))?;
                    }
                    tex.push_str("\\end{minipage}\\hfill\n");
                } else {
                    caption(&mut tex, b, &text, panel.is_some())?;
                    if acm && kind == "figure" {
                        if let Some(alt) = b.alt.as_deref().filter(|a| !a.trim().is_empty()) {
                            writeln!(tex, "\\Description{{{}}}", escape(alt))?;
                        } else {
                            out.warnings.push(format!(
                                "line {}: supply alternative text for this ACM figure.",
                                b.line.unwrap_or_default()
                            ));
                        }
                    }
                    if panel.is_some() {
                        tex.push_str("\\end{subfigure}\\hfill\n");
                    } else {
                        end_figure(&mut tex, conference && b.span_all);
                    }
                }
            }
            "table" => {
                if panel.is_some() {
                    return Err(at(
                        b,
                        "a table cannot float inside a LaTeX subfigure".into(),
                    ));
                }
                continued_tables |=
                    crate::tables::write(&mut tex, b, conference, &text, &doc.notation)
                        .map_err(|e| at(b, e))?;
            }
            "index" => tex.push_str("\n\\section*{Index}\n"),
            "index-entry" => writeln!(tex, "\n\\noindent {}{text}", escape(&b.prefix))?,
            "bibliography" => writeln!(tex, "\n{}", crate::bibliography(paper, settings))?,
            _ => {
                return Err(format!(
                    "line {}: unsupported LaTeX block {kind}",
                    b.line.unwrap_or_default()
                )
                .into());
            }
        }
        let end = line + tex[start..].bytes().filter(|&b| b == b'\n').count();
        if end > line {
            out.blocks.push((i, line..end));
        }
        if let Some(origin) = b.line
            && end > line
        {
            out.lines.push((line..end, origin));
        }
        line = end;
    }
    if options.body_only && template == Template::Thesis && front == paper.blocks.len() {
        thesis_sections(&mut tex, settings)?;
    }
    if !options.body_only {
        // Flush outstanding continuation floats before acmart balances
        // the final pair of columns. Otherwise whole floats can disappear.
        if acm && continued_tables {
            tex.push_str("\n\\clearpage\n");
        }
        tex.push_str("\n\\end{document}\n");
    }
    Ok(tex)
}

fn at(b: &Block, e: Box<dyn std::error::Error>) -> Box<dyn std::error::Error> {
    format!("line {}: {}: {e}", b.line.unwrap_or_default(), b.kind).into()
}

struct Document<'a> {
    notation: crate::notation::Notation<'a>,
    blocks: &'a [Block],
    template: Template,
    settings: &'a Settings,
    statements: Statements<'a>,
    thesis_chapters: std::collections::BTreeSet<&'a str>,
    by_id: BTreeMap<&'a str, &'a Block>,
}

impl Document<'_> {
    fn frontmatter<'a>(
        &self,
        tex: &mut String,
        paper: &'a Paper,
        out: &mut Project,
        front_count: usize,
    ) -> Result<Option<&'a Block>> {
        let options = self.settings.options;
        let anonymous = self.settings.anonymous;
        let ieee = self.template == Template::Ieee;
        let acm = self.template == Template::Acm;
        let conference = ieee || acm;
        let front = paper.blocks[..front_count].iter();
        let title = front.clone().find(|b| b.kind == "title");
        if conference {
            if title.is_none()
                || (!anonymous && !front.clone().any(|b| b.kind == "byline"))
                || !front.clone().any(|b| b.kind == "abstract")
            {
                out.warnings.push("Incomplete conference manuscript. Check the title, authors and abstract before submission.".into());
            }
            if !anonymous
                && front.clone().filter(|b| b.kind == "byline").any(|b| {
                    b.author.as_ref().is_none_or(|a| {
                        a.affiliation.is_none()
                            || a.email.is_none()
                            || (acm && (a.city.is_none() || a.country.is_none()))
                    })
                })
            {
                out.warnings.push(if acm {
                    "Complete author affiliations, including institution, city, country and email."
                } else {
                    "Complete author affiliations and email addresses before submission."
                }.into());
            }
            if paper.publication.keywords.is_none() {
                out.warnings.push("Add keywords before submission.".into());
            }
            out.warnings.push(if ieee {
                "IEEE conference draft. Check conference-specific notices before submission."
            } else {
                "ACM conference draft. Check CCS concepts and venue metadata. Apply ACM rights information and restore its reference format before publication."
            }.into());
        }
        if !options.body_only {
            let authors = if anonymous {
                vec![("Anonymous".to_owned(), None)]
            } else {
                front
                    .clone()
                    .filter(|b| b.kind == "byline")
                    .map(|b| Ok((self.prose(b)?, b.author.as_deref())))
                    .collect::<Result<Vec<_>>>()?
            };
            let heading = title
                .map(|b| self.prose(b))
                .transpose()?
                .unwrap_or_default();
            let summary = if journal(self.template) || acm || self.template == Template::Thesis {
                front
                    .clone()
                    .filter(|b| b.kind == "abstract")
                    .map(|b| self.prose(b))
                    .collect::<Result<Vec<_>>>()?
                    .join("\n\n")
            } else {
                String::new()
            };
            let publication = &paper.publication;
            if journal(self.template) {
                tex.push_str("\n\\begin{document}\n");
                crate::metadata::publisher_title(
                    tex,
                    self.template,
                    &heading,
                    &authors,
                    &summary,
                    publication,
                )?;
            } else {
                if acm {
                    if anonymous {
                        crate::metadata::acm_publication(tex, &Default::default())?;
                    } else {
                        crate::metadata::acm_publication(tex, publication)?;
                    }
                }
                let make_title = title.is_some() || conference;
                if make_title {
                    writeln!(tex, "\n\\title{{{heading}}}")?;
                    let authors = authors
                        .iter()
                        .map(|(name, data)| {
                            crate::metadata::author(name, *data, Some(self.template))
                        })
                        .collect::<Result<Vec<_>>>()?;
                    let venue = if anonymous {
                        String::new()
                    } else {
                        crate::metadata::venue(publication)
                    };
                    match self.template {
                        Template::Acm => tex.push_str(&authors.concat()),
                        Template::Ieee => {
                            writeln!(tex, "\\author{{{}}}", authors.join("\n\\and\n"))?;
                            if !venue.is_empty() {
                                writeln!(tex, "\\IEEEspecialpapernotice{{{venue}}}")?;
                            }
                        }
                        _ => writeln!(
                            tex,
                            "\\author{{{}}}\n\\date{{{venue}}}",
                            authors.join(" \\and ")
                        )?,
                    }
                }
                tex.push_str("\n\\begin{document}\n");
                if self.template == Template::Thesis {
                    tex.push_str("\\frontmatter\n");
                }
                if acm {
                    if !summary.is_empty() {
                        writeln!(tex, "\\begin{{abstract}}\n{summary}\n\\end{{abstract}}")?;
                    }
                    crate::metadata::keywords(tex, publication, options)?;
                }
                if make_title {
                    tex.push_str("\\maketitle\n");
                    if acm
                        && authors
                            .iter()
                            .any(|(_, data)| data.is_some_and(|a| a.corresponding))
                    {
                        tex.push_str(ACM_AFTER_TITLE);
                    }
                    if !acm
                        && self.template != Template::Thesis
                        && !front.clone().any(|b| b.kind == "abstract")
                    {
                        crate::metadata::keywords(tex, publication, options)?;
                    }
                }
                if self.template == Template::Thesis {
                    if !summary.is_empty() {
                        writeln!(
                            tex,
                            "\\chapter*{{Abstract}}\n\\addcontentsline{{toc}}{{chapter}}{{Abstract}}\n{summary}"
                        )?;
                    }
                    crate::metadata::keywords(tex, publication, options)?;
                    thesis_sections(tex, self.settings)?;
                    if !paper.blocks.iter().any(|b| b.outline_level.is_some()) {
                        tex.push_str("\\tableofcontents\n");
                    }
                    tex.push_str("\\mainmatter\n");
                }
            }
        }
        if !anonymous && let Some(note) = &paper.side_note {
            writeln!(tex, "\\marginpar{{{}}}", escape(note))?;
            out.warnings
                .push("The repeated page note appears once as a margin note.".into());
        }
        Ok(title)
    }

    fn prose(&self, b: &Block) -> Result<String> {
        let mut s = String::new();
        for run in &b.inlines {
            if run.format.bold {
                s.push_str("\\textbf{");
            }
            if run.format.italic {
                s.push_str("\\emph{");
            }
            match &run.kind {
                InlineKind::Text(t) => s.push_str(&crate::typography::breakable(t, 32)),
                InlineKind::Literal(t) => {
                    write!(s, "\\texttt{{{}}}", crate::typography::breakable(t, 24))?
                }
                InlineKind::Strong(t) => {
                    write!(s, "\\textbf{{{}}}", crate::typography::breakable(t, 24))?
                }
                InlineKind::Emphasis(t) => {
                    write!(s, "\\emph{{{}}}", crate::typography::breakable(t, 24))?
                }
                InlineKind::Citation(i) => s.push_str(
                    &crate::citation(b.cites.get(*i).ok_or("missing citation")?, self.settings)
                        .map_err(|e| at(b, e))?,
                ),
                InlineKind::Math(i) => {
                    let tree = b.math.get(*i).ok_or("missing inline equation")?;
                    let expanded = math::render(tree).map_err(|e| at(b, e))?;
                    write!(s, "${}$", self.notation.select(tree, expanded))?;
                }
                InlineKind::Reference {
                    target,
                    label,
                    target_node,
                    custom,
                } => {
                    let block = self
                        .by_id
                        .get(target.as_str())
                        .filter(|b| b.node == *target_node)
                        .ok_or_else(|| at(b, "missing reference target".into()))?;
                    self.reference(&mut s, block, label, *custom)?;
                }
                InlineKind::External { url, label } => {
                    if !notum_model::valid_https(url) {
                        return Err("invalid external link".into());
                    }
                    let url = url
                        .replace('%', "\\%")
                        .replace('#', "\\#")
                        .replace('&', "\\&")
                        .replace('$', "\\$")
                        .replace('_', "\\_");
                    write!(
                        s,
                        "\\href{{{url}}}{{{}}}",
                        crate::typography::breakable(label, 24)
                    )?;
                }
                InlineKind::Footnote(n) => {
                    let note = self
                        .by_id
                        .get(format!("footnote-{n}").as_str())
                        .ok_or("missing inline footnote")?;
                    if b.kind != "p" || !note.inline_note {
                        return Err("invalid inline footnote".into());
                    }
                    write!(s, "\\footnote{{{}}}", self.prose(note)?)?;
                }
            }
            if run.format.italic {
                s.push('}');
            }
            if run.format.bold {
                s.push('}');
            }
        }
        Ok(s)
    }

    // The parser knows whether the user supplied link text. Comparing text
    // with a formatted counter would silently rewrite e.g. text: "1" in IEEE.
    fn reference(&self, s: &mut String, block: &Block, label: &str, custom: bool) -> Result<()> {
        let id = &block.id;
        let kind = block.kind.as_str();
        let fixed =
            custom || kind == "proof" || (kind == "theorem" && !self.statements.numbered(block));
        if fixed {
            write!(s, "\\hyperref[{id}]{{{}}}", escape(label))?;
            return Ok(());
        }
        if let Some((prefix, _)) = label.split_once('\u{a0}') {
            let prefix = match (kind, self.template) {
                ("chapter", t) if !has_chapters(t) => "Section",
                ("section", _) if self.thesis_chapters.contains(id.as_str()) => "Chapter",
                _ => prefix,
            };
            write!(s, "{}~", escape(prefix))?;
        }
        // IEEEtran uses minipages instead of subcaption counters. Keep
        // the child as the link target, and read its parent's live number.
        if minipages(self.template)
            && matches!(kind, "figure" | "subcaption")
            && let Some(c) = block.container.as_ref().filter(|c| c.panel)
        {
            let panel = self
                .blocks
                .get(c.end.saturating_sub(1))
                .filter(|p| p.kind == "panel")
                .ok_or("missing parent panel")?;
            write!(
                s,
                "\\hyperref[{id}]{{\\ref*{{{}}}{}}}",
                panel.id,
                escape(block.prefix.trim())
            )?;
        } else if kind == "equation"
            && block
                .display_tree
                .as_ref()
                .is_some_and(|t| t.root().attribute("data-tag-star") != Some("true"))
        {
            write!(s, "\\eqref{{{id}}}")?;
        } else {
            write!(s, "\\ref{{{id}}}")?;
        }
        Ok(())
    }
}

fn caption(s: &mut String, b: &Block, text: &str, subfigure: bool) -> Result<()> {
    if text.is_empty() && !subfigure {
        s.push_str("\\refstepcounter{figure}");
    } else {
        write!(s, "\\caption{{{text}}}")?;
    }
    writeln!(s, "\\label{{{}}}", b.id)?;
    if !b.note.is_empty() {
        writeln!(s, "\\par{{\\small {}}}", escape(&b.note))?;
    }
    Ok(())
}
