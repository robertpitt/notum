//! Write the logical manuscript. Leave counters, line breaking and floats to LaTeX.
use crate::{Options, Project, Result, Template, escape, math};
use notum_model::{Block, InlineKind, Paper};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

fn preamble(paper: &Paper, out: &mut Project, options: Options) -> Result<String> {
    let mut tex = String::new();
    let template = options.template;
    let ieee = template == Template::Ieee;
    let acm = template == Template::Acm;
    let conference = ieee || acm;
    let article = conference || template == Template::Article;
    let has = |kind: &str| paper.blocks.iter().any(|b| b.kind == kind);
    let mut packages = String::new();
    if has("equation")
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
    if !conference && (has("theorem") || has("proof")) {
        packages.push_str("\\usepackage{amsthm}\n");
    }
    if !acm && has("figure") {
        packages.push_str("\\usepackage{graphicx}\n");
    }
    if !ieee && has("panel") {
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
    packages.push_str(&crate::bibliography_preamble(paper, template));
    // A report resets the page number after its title page. Generate unique
    // link destinations even when the same page number occurs twice.
    if matches!(options.template, Template::Report) {
        packages.push_str("\\usepackage[hidelinks,hypertexnames=false]{hyperref}\n");
    } else if !acm {
        packages.push_str("\\usepackage[hidelinks]{hyperref}\n");
    }
    if !acm && has("theorem") {
        packages.push_str("\\newtheorem{theorem}{Theorem}\n");
    }
    if options.body_only {
        tex.push_str("% Add the following to the enclosing document's preamble as needed.\n");
        for line in packages.lines() {
            writeln!(tex, "% {line}")?;
        }
    } else {
        match template {
            Template::Ieee => tex.push_str("\\documentclass[conference]{IEEEtran}\n"),
            Template::Acm => tex.push_str("\\documentclass[sigconf]{acmart}\n"),
            _ => writeln!(tex, "\\documentclass{{{}}}", template.name())?,
        }
        tex.push_str(&packages);
    }
    if article && has("chapter") {
        out.warnings.push(
            "This class uses sections for chapters. Select report or book for chapter headings."
                .into(),
        );
    }
    if !options.body_only && has("subsubsection") && (!article || has("chapter") || has("appendix"))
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

pub(crate) fn write(paper: &Paper, out: &mut Project, options: Options) -> Result<String> {
    let mut tex = preamble(paper, out, options)?;
    let template = options.template;
    let ieee = template == Template::Ieee;
    let acm = template == Template::Acm;
    let conference = ieee || acm;
    let article = conference || template == Template::Article;
    // ACM numbers theorems by section. Forward links must use its counter
    // for targets emitted as native theorem environments.
    let mut theorems = BTreeSet::new();
    for b in &paper.blocks {
        if b.kind == "theorem" && b.prefix == format!("Theorem {}. ", theorems.len() + 1) {
            theorems.insert(b.id.as_str());
        }
    }
    let doc = Document {
        blocks: &paper.blocks,
        template,
        theorems,
        by_id: paper.blocks.iter().map(|b| (b.id.as_str(), b)).collect(),
    };
    let title = doc.frontmatter(&mut tex, paper, out, options)?;
    let make_title = !options.body_only && (title.is_some() || conference);
    let mut lists = Vec::new();
    let mut appendix = false;
    let mut equations = 0;
    let mut chapter = false;
    let mut continued_tables = false;
    let mut line = tex.lines().count() + 1;
    for (i, b) in paper.blocks.iter().enumerate() {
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
                tex.push_str("\n\\begin{figure}[htbp]\n\\centering\n");
            }
            if let Some(col) = c.column
                && (c.first == i
                    || paper.blocks[i - 1]
                        .container
                        .as_ref()
                        .and_then(|prev| prev.column)
                        != Some(col))
            {
                // The caption package behind subcaption overrides IEEEtran's
                // own caption formatting. Use ordinary minipages in that class.
                let env = if ieee { "minipage" } else { "subfigure" };
                writeln!(
                    tex,
                    "\\begin{{{env}}}[t]{{{:.4}\\linewidth}}\n\\centering",
                    c.widths[col] * 0.95
                )?;
            }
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
                if !venue.is_empty() {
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
            "abstract" if acm && make_title => {}
            "abstract" => {
                match template {
                    Template::Book => writeln!(tex, "\n\\chapter*{{Abstract}}\n{text}")?,
                    Template::Acm => writeln!(tex, "\n\\section*{{Abstract}}\n{text}")?,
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
                    _ => kind,
                };
                writeln!(tex, "\n\\{command}{{{text}}}\\label{{{id}}}")?;
            }
            "p" => {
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
            "theorem" if doc.theorems.contains(id.as_str()) => {
                writeln!(
                    tex,
                    "\n\\begin{{theorem}}\\label{{{id}}}\n{text}\n\\end{{theorem}}"
                )?;
            }
            // Custom theorem counters, names and tags are resolved together in the prefix.
            "theorem" => writeln!(
                tex,
                "\n\\phantomsection\\label{{{id}}}\\noindent\\textbf{{{}}} {text}",
                escape(b.prefix.trim_end())
            )?,
            "proof" if ieee => writeln!(
                tex,
                "\n\\begin{{IEEEproof}}[{}]\\phantomsection\\label{{{id}}}\n{text}\n\\end{{IEEEproof}}",
                escape(b.prefix.trim_end_matches(['.', ' ']))
            )?,
            "proof" => writeln!(
                tex,
                "\n\\begin{{proof}}[{}]\\phantomsection\\label{{{id}}}\n{text}\n\\end{{proof}}",
                escape(b.prefix.trim_end_matches(['.', ' ']))
            )?,
            "equation" => {
                let tree = b.display_tree.as_ref().ok_or("missing display equation")?;
                let body = math::display(tree, conference).map_err(|e| at(b, e))?;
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
            }
            "code" => crate::typography::code(&mut tex, &b.text, conference)?,
            "panel" => writeln!(tex, "\\caption{{{text}}}\\label{{{id}}}\n\\end{{figure}}")?,
            "subcaption" | "figure" => {
                if panel.is_none() {
                    tex.push_str("\n\\begin{figure}[htbp]\n\\centering\n");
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
                    writeln!(
                        tex,
                        "\\includegraphics[width={width}\\linewidth,height=0.8\\textheight,keepaspectratio]{{{path}}}"
                    )?;
                }
                if ieee && panel.is_some() {
                    writeln!(
                        tex,
                        "\\par\\phantomsection\\label{{{id}}}{}{text}\n\\end{{minipage}}\\hfill",
                        escape(&b.prefix)
                    )?;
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
                    tex.push_str(if panel.is_some() {
                        "\\end{subfigure}\\hfill\n"
                    } else {
                        "\\end{figure}\n"
                    });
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
                    crate::tables::write(&mut tex, b, conference, &text).map_err(|e| at(b, e))?;
            }
            "index" => tex.push_str("\n\\section*{Index}\n"),
            "index-entry" => writeln!(tex, "\n\\noindent {}{text}", escape(&b.prefix))?,
            "bibliography" => writeln!(tex, "\n{}", crate::bibliography(paper, template))?,
            _ => {
                return Err(format!(
                    "line {}: unsupported LaTeX block {kind}",
                    b.line.unwrap_or_default()
                )
                .into());
            }
        }
        let end = line + tex[start..].bytes().filter(|&b| b == b'\n').count();
        if let Some(origin) = b.line
            && end > line
        {
            out.lines.push((line..end, origin));
        }
        line = end;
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
    blocks: &'a [Block],
    template: Template,
    theorems: BTreeSet<&'a str>,
    by_id: BTreeMap<&'a str, &'a Block>,
}

impl Document<'_> {
    fn frontmatter<'a>(
        &self,
        tex: &mut String,
        paper: &'a Paper,
        out: &mut Project,
        options: Options,
    ) -> Result<Option<&'a Block>> {
        let ieee = self.template == Template::Ieee;
        let acm = self.template == Template::Acm;
        let conference = ieee || acm;
        let front = paper
            .blocks
            .iter()
            .take_while(|b| matches!(b.kind.as_str(), "title" | "byline" | "abstract"));
        let title = front.clone().find(|b| b.kind == "title");
        if conference {
            if title.is_none()
                || !front.clone().any(|b| b.kind == "byline")
                || !front.clone().any(|b| b.kind == "abstract")
            {
                out.warnings.push("Incomplete conference manuscript. Check the title, authors and abstract before submission.".into());
            }
            if front.clone().filter(|b| b.kind == "byline").any(|b| {
                b.author.as_ref().is_none_or(|a| {
                    a.affiliation.is_none()
                        || a.email.is_none()
                        || (acm && (a.city.is_none() || a.country.is_none()))
                })
            }) {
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
        let make_title = !options.body_only && (title.is_some() || conference);
        let publication = &paper.publication;
        if !options.body_only {
            if acm {
                crate::metadata::acm_publication(tex, publication)?;
            }
            if make_title {
                let authors = front
                    .clone()
                    .filter(|b| b.kind == "byline")
                    .map(|b| {
                        crate::metadata::author(
                            &self.prose(b)?,
                            b.author.as_deref(),
                            Some(self.template),
                        )
                    })
                    .collect::<Result<Vec<_>>>()?;
                let heading = title
                    .map(|b| self.prose(b))
                    .transpose()?
                    .unwrap_or_default();
                writeln!(tex, "\n\\title{{{heading}}}")?;
                let venue = crate::metadata::venue(publication);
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
            if acm {
                // acmart captures the abstract as part of the title block.
                let abstracts = front
                    .clone()
                    .filter(|b| b.kind == "abstract")
                    .map(|b| self.prose(b))
                    .collect::<Result<Vec<_>>>()?;
                if !abstracts.is_empty() {
                    writeln!(
                        tex,
                        "\\begin{{abstract}}\n{}\n\\end{{abstract}}",
                        abstracts.join("\n\n")
                    )?;
                }
            }
            if acm {
                crate::metadata::keywords(tex, publication, options)?;
            }
            if make_title {
                tex.push_str("\\maketitle\n");
                if !acm && !front.clone().any(|b| b.kind == "abstract") {
                    crate::metadata::keywords(tex, publication, options)?;
                }
            }
        }
        if let Some(note) = &paper.side_note {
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
                    &crate::citation(b.cites.get(*i).ok_or("missing citation")?, self.template)
                        .map_err(|e| at(b, e))?,
                ),
                InlineKind::Math(i) => write!(
                    s,
                    "${}$",
                    math::render(b.math.get(*i).ok_or("missing inline equation")?)
                        .map_err(|e| at(b, e))?
                )?,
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
        let fixed = custom
            || kind == "proof"
            || (kind == "theorem" && !self.theorems.contains(id.as_str()));
        if fixed {
            write!(s, "\\hyperref[{id}]{{{}}}", escape(label))?;
            return Ok(());
        }
        if let Some((prefix, _)) = label.split_once('\u{a0}') {
            let prefix = match (kind, self.template) {
                ("chapter", Template::Article | Template::Ieee | Template::Acm) => "Section",
                _ => prefix,
            };
            write!(s, "{}~", escape(prefix))?;
        }
        // IEEEtran uses minipages instead of subcaption counters. Keep
        // the child as the link target, and read its parent's live number.
        if self.template == Template::Ieee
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
        write!(s, "\\refstepcounter{{{}}}", b.kind)?;
    } else {
        write!(s, "\\caption{{{text}}}")?;
    }
    writeln!(s, "\\label{{{}}}", b.id)?;
    if !b.note.is_empty() {
        writeln!(s, "\\par{{\\small {}}}", escape(&b.note))?;
    }
    Ok(())
}
