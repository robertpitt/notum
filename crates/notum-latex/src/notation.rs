//! Editable aliases are optional. The normal tree writer supplies the fallback
//! for complex syntax, lexical conflicts and names taken by the target class.
use crate::{Result, Settings, math};
use notum_math_syntax::{Element, Kind, Tree};
use notum_model::{CellRun, MathSource, Paper};
use std::{collections::BTreeMap, fmt::Write};

mod tokens;
use tokens::{portable_name, tokens};

struct Candidate<'a> {
    id: &'a str,
    expression: String,
    definitions: BTreeMap<&'a str, String>,
}

// Text catcodes differ from math mode. Escape these via the normal writer,
// including when a macro parameter supplied the special characters.
fn needs_escaping(node: &Element) -> bool {
    ((node.kind == Kind::Text || node.attribute("form") == Some("prefix"))
        && node.text().is_some_and(|s| s.contains(['_', '^', '~'])))
        || node.children.iter().any(needs_escaping)
}

fn candidate<'a>(tree: &'a Tree, source: &'a MathSource, narrow: bool) -> Option<Candidate<'a>> {
    let id = tree.root().id.as_str();
    if needs_escaping(tree.root()) {
        return None;
    }
    // Never trust a stale spelling attached to a different expression.
    let expanded = source.expand_mapped().ok()?;
    let mut cuts = Vec::new();
    let replay = if let Some(n) = id.strip_prefix("math-inline-") {
        notum_math_syntax::inline_tree(&expanded.text, n, false).ok()?
    } else if let Some(n) = id.strip_prefix("math-cell-") {
        notum_math_syntax::inline_tree(&expanded.text, n, true).ok()?
    } else {
        let n = id.strip_prefix("math-")?.parse().ok()?;
        let (replay, spans) = notum_math_syntax::mapped_tree(&expanded.text, n).ok()?;
        // Use the same line breaks in both branches. An operator hidden inside
        // an invocation cannot divide that invocation into editable pieces.
        for (index, gap) in math::breaks(tree, narrow) {
            let serial: usize = tree.root().children[index]
                .id
                .rsplit_once('-')?
                .1
                .parse()
                .ok()?;
            let span = &spans[spans.binary_search_by_key(&serial, |(key, _)| *key).ok()?].1;
            let original = expanded.original_span(span.clone());
            if source.expression().get(original.clone())? != expanded.text.get(span.clone())? {
                return None;
            }
            cuts.push((original, gap));
        }
        replay
    };
    if replay.ne(tree) {
        return None;
    }
    // Tags are already emitted by the display writer. Remove a matching
    // literal only. Commands constructing tags use the expanded writer.
    let mut input = source.expression().to_owned();
    if let Some(tag) = tree.root().attribute("data-tag") {
        let star = if tree.root().attribute("data-tag-star").is_some() {
            "*"
        } else {
            ""
        };
        let mut matched = false;
        let symbols = tag.replace('∗', "*").replace('−', "-");
        for value in [tag.to_owned(), format!(r"${symbols}$")] {
            let literal = format!(r"\tag{star}{{{value}}}");
            if input.contains(&literal) {
                input = input.replacen(&literal, &" ".repeat(literal.len()), 1);
                matched = true;
                break;
            }
        }
        if !matched {
            return None;
        }
    }
    let mut expression = String::new();
    let mut start = 0;
    for (span, gap) in cuts {
        if start == 0 {
            expression.push_str(r"\begin{gathered}");
        }
        expression.push_str(&tokens(input.get(start..span.start)?, Some(source), 0)?);
        expression.push_str(r" \\ {}");
        start = if gap { span.end } else { span.start };
    }
    expression.push_str(&tokens(input.get(start..)?, Some(source), 0)?);
    if start != 0 {
        expression.push_str(r"\end{gathered}");
    }
    let mut definitions = BTreeMap::new();
    for cmd in source.declarations() {
        if !portable_name(cmd.name) {
            return None;
        }
        let mut definition = format!(r"\newcommand{{\{}}}", cmd.name);
        if cmd.args != 0 {
            write!(definition, "[{}]", cmd.args).ok()?;
        }
        if let Some(value) = cmd.default {
            write!(definition, "[{}]", tokens(value, Some(source), 0)?).ok()?;
        }
        let body = tokens(cmd.body, Some(source), cmd.args)?;
        write!(definition, "{{{body}}}").ok()?;
        definitions.insert(cmd.name, definition);
    }
    Some(Candidate {
        id,
        expression,
        definitions,
    })
}

// Control words must contain only ASCII letters.
fn selector(mut n: usize) -> String {
    let mut name = String::from("NotumMath");
    loop {
        name.push((b'A' + (n % 26) as u8) as char);
        n /= 26;
        if n == 0 {
            return name;
        }
    }
}

#[derive(Default)]
pub(crate) struct Notation<'a> {
    // Root ID -> (class-conflict selector, authored expression).
    expressions: BTreeMap<&'a str, (String, String)>,
}

impl<'a> Notation<'a> {
    pub(crate) fn prepare(paper: &'a Paper, settings: &Settings, out: &mut String) -> Result<Self> {
        let mut result = Self::default();
        if settings.options.body_only || settings.custom.is_some() {
            return Ok(result);
        }
        let mut candidates = Vec::new();
        for b in &paper.blocks {
            if b.math_sources.is_empty() || (settings.anonymous && b.kind == "byline") {
                continue;
            }
            let cells = b
                .table
                .iter()
                .flat_map(|t| t.cells.iter().flatten())
                .flat_map(|c| &c.runs)
                .filter_map(|r| match r {
                    CellRun::Math(tree) => Some(tree),
                    _ => None,
                });
            let template = settings.options.template;
            let narrow =
                template.conference() || (template == crate::Template::Revtex && !b.span_all);
            for tree in b.math.iter().chain(&b.display_tree).chain(cells) {
                if let Some(source) = b.math_sources.get(&tree.root().id)
                    && let Some(item) = candidate(tree, source, narrow)
                {
                    candidates.push(item);
                }
            }
        }

        // Scoped names cannot safely become a single global definition when
        // their replacement, arity or default differs between uses.
        let mut definitions = BTreeMap::new();
        for item in &candidates {
            for (&name, body) in &item.definitions {
                let entry = definitions.entry(name).or_insert(Some(body));
                if *entry != Some(body) {
                    *entry = None;
                }
            }
        }
        let mut groups = BTreeMap::new();
        let mut users = BTreeMap::<_, Vec<_>>::new();
        for item in &candidates {
            let names: Vec<_> = item.definitions.keys().copied().collect();
            if names.iter().any(|name| definitions[name].is_none()) {
                continue;
            }
            let n = groups.len();
            let control = groups.entry(names.clone()).or_insert_with(|| {
                let control = selector(n);
                for name in names {
                    users.entry(name).or_default().push(control.clone());
                }
                control
            });
            result
                .expressions
                .insert(item.id, (control.clone(), item.expression.clone()));
        }
        if !users.is_empty() {
            // Test class names before defining anything. A conflicting class
            // command stays untouched and only affected expressions fall back.
            out.push_str(
                r"% Editable mathematics. Use expanded forms for existing class commands.
\makeatletter
\newcommand{\NotumDeclare}[1]{%
  \ifcsname #1\endcsname\expandafter\@secondoftwo\else\expandafter\@firstoftwo\fi}
",
            );
            for control in groups.values() {
                writeln!(out, r"\let\{control}\@firstoftwo")?;
            }
            for (name, controls) in users {
                writeln!(
                    out,
                    "\\NotumDeclare{{{name}}}{{%\n{}",
                    definitions[name].unwrap()
                )?;
                out.push_str("}{%");
                for control in controls {
                    write!(out, "\n  \\let\\{control}\\@secondoftwo")?;
                }
                out.push_str("\n}\n");
            }
            out.push_str("\\makeatother\n");
        }
        Ok(result)
    }

    pub(crate) fn select(&self, tree: &Tree, expanded: String) -> String {
        if let Some((control, body)) = self.expressions.get(tree.root().id.as_str()) {
            if expanded.starts_with(r"\NotumFit{") {
                format!(r"\{control}{{\NotumFit{{{body}}}}}{{{expanded}}}")
            } else {
                format!(r"\{control}{{{body}}}{{{expanded}}}")
            }
        } else {
            expanded
        }
    }
}
