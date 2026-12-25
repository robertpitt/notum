//! Name completion from raw directive headers. Never expand a manuscript
//! to answer a query, including when the current expression is incomplete.
use super::{Completion, CompletionKind, Query, covers};
use notum_schema::CommandSpec;
use notum_syntax::{
    Command, Token, TokenKind,
    program::{delimiter, fields},
};
use std::{collections::BTreeMap, fmt::Write, ops::Range};

fn identifier(header: &str) -> &str {
    header
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .next()
        .unwrap_or("")
}

fn params(header: &str) -> impl Iterator<Item = &str> {
    let args = header.split_once('(').and_then(|(_, s)| s.split_once(')'));
    args.map_or("", |(s, _)| s)
        .split(',')
        .take(32)
        .map(|s| identifier(s.trim()))
        .filter(|s| !s.is_empty())
}

fn call(item: &mut Completion, header: &str, suffix: &str) {
    if suffix.trim_start().starts_with('(') {
        return;
    }
    let mut template = format!("{}(", item.label);
    for (i, name) in params(header).enumerate() {
        if i > 0 {
            template.push_str(", ");
        }
        write!(template, "${{{}:{name}}}", i + 1).unwrap();
    }
    template.push_str(")${0}");
    item.snippet = Some(template);
}

impl<'a> Query<'a> {
    // Commands occur in source order. Consider declarations in ancestor
    // bodies only. The current declaration can contribute its parameters.
    fn headers(&self) -> impl Iterator<Item = (&'a str, &'a str, bool, &'a Command)> + '_ {
        self.tree
            .commands
            .iter()
            .take_while(|c| c.span.start < self.offset)
            .filter_map(|c| {
                let kind = self.name(c);
                if !matches!(
                    kind,
                    "let" | "fn" | "define" | "for" | "style" | "template" | "master"
                ) || self
                    .parent(c)
                    .is_some_and(|p| !p.body.as_ref().is_some_and(|b| covers(b, self.offset)))
                {
                    return None;
                }
                if kind == "define" && self.parent(c).is_some_and(|p| self.name(p) == "math") {
                    return None;
                }
                let header = &self.source[c.arguments.clone()?];
                if kind == "for" && !c.body.as_ref().is_some_and(|b| covers(b, self.offset)) {
                    return None;
                }
                let active = c.span.end > self.offset
                    || c.body.as_ref().is_some_and(|r| covers(r, self.offset))
                    || c.arguments.as_ref().is_some_and(|r| covers(r, self.offset));
                if kind == "style"
                    && let Some(arg) = c.args.first()
                {
                    return Some(("visual", &self.source[arg.value.clone()], active, c));
                }
                Some((kind, header, active, c))
            })
    }

    pub(super) fn components(&self, range: Range<usize>) -> Vec<Completion> {
        let prefix = &self.source[range.start + 1..self.offset];
        let mut items = Vec::new();
        for (kind, header, active, _) in self.headers() {
            if kind != "define" || active {
                continue;
            }
            let name = identifier(header);
            if name.is_empty() || !name.starts_with(prefix) {
                continue;
            }
            let mut item = Completion::new(
                CompletionKind::Command,
                &format!("@{name}"),
                "Component",
                range.clone(),
            );
            call(&mut item, header, &self.source[range.end..]);
            items.push(item);
        }
        items.reverse();
        items
    }

    fn style_targets(
        &self,
        masters: bool,
        spec: Option<&CommandSpec>,
    ) -> BTreeMap<&'a str, &'a str> {
        let mut rules = BTreeMap::from([("article", "page"), ("article-v1", "page")]);
        for (kind, header, active, cmd) in self.headers() {
            if active
                || !matches!(kind, "style" | "template" | "master" | "visual")
                || (kind == "master") != masters
            {
                continue;
            }
            let mut words = header.split_whitespace();
            let Some(name) = words.next() else { continue };
            let owner = match (kind, words.next(), words.next()) {
                ("visual", _, _) => {
                    // A style must fit the *contextual* command. A line can be a
                    // chart series or a drawing path. Values may still be bound
                    // or incomplete, so only check the authored property names.
                    if let Some(spec) = spec
                        && spec.name != "with"
                        && let Some(body) = &cmd.body
                        && fields(&self.source[body.clone()], true).any(|part| {
                            part.split_once(':').is_some_and(|(key, _)| {
                                spec.option(key.trim())
                                    .is_none_or(|field| field.position.is_some())
                            })
                        })
                    {
                        rules.remove(name);
                        continue;
                    }
                    "*"
                }
                ("master", _, _) => "master",
                ("template", _, _) => "page",
                (_, Some("for"), Some(c)) => c.trim_start_matches('@'),
                (_, Some("extends"), Some(id)) => match rules.get(id) {
                    Some(owner) => *owner,
                    None => continue,
                },
                _ => "paragraph",
            };
            rules.insert(name, owner);
        }
        rules
    }

    pub(super) fn styles(&self, target: Option<&str>) -> Vec<Completion> {
        self.matching_styles(target, None)
    }

    pub(super) fn matching_styles(
        &self,
        target: Option<&str>,
        spec: Option<&CommandSpec>,
    ) -> Vec<Completion> {
        let range = self.word(|c| c.is_ascii_alphanumeric() || "_-".contains(c));
        let prefix = &self.source[range.start..self.offset];
        self.style_targets(target == Some("master"), spec)
            .into_iter()
            .filter(|(name, owner)| {
                name.starts_with(prefix)
                    && target.map_or(!matches!(*name, "article" | "article-v1"), |t| {
                        *owner == t || *owner == "*" && t != "master"
                    })
            })
            .map(|(name, owner)| {
                Completion::new(
                    CompletionKind::Value,
                    name,
                    if owner == "master" {
                        "Page master"
                    } else if owner == "page" {
                        "Page template"
                    } else {
                        "Named style"
                    },
                    range.clone(),
                )
            })
            .collect()
    }

    // Only offer direct names whose declared type or literal matches the field.
    // This keeps completion independent of expansion, even in a broken draft.
    pub(super) fn option_bindings(
        &self,
        field: &notum_schema::ArgumentSpec,
        range: Range<usize>,
    ) -> Vec<Completion> {
        use notum_schema::ValueType::*;
        let expected = match field.kind {
            TrackWidths | TableWidths | RegionList | AlignmentList => "list",
            FeatureMap => "record",
            Color | Ink => "color",
            _ if field.choices().contains(&"true") => "bool",
            _ => return vec![],
        };
        let prefix = &self.source[range.start..self.offset];
        let mut names = BTreeMap::new();
        for (kind, header, active, _) in self.headers() {
            if kind != "let" || active {
                continue;
            }
            let Some((decl, expression)) = header.split_once('=') else {
                continue;
            };
            let name = identifier(decl);
            if name.is_empty() || !name.starts_with(prefix) {
                continue;
            }
            if expected == "color" {
                let value = expression.trim();
                let palette = value.strip_prefix('"').and_then(|v| v.strip_suffix('"'));
                let valid = field.validate(value).is_ok()
                    || palette.is_some_and(|name| field.choices().contains(&name));
                names.insert(name, if valid { "color" } else { "" });
                continue;
            }
            let ty = decl
                .split_once(':')
                .map(|(_, annotation)| annotation.trim())
                .unwrap_or_else(|| match expression.trim() {
                    "true" | "false" => "bool",
                    s if s.starts_with('[') => "list",
                    s if s.starts_with('{') => "record",
                    _ => "",
                });
            names.insert(name, ty);
        }
        names
            .into_iter()
            .filter(|(_, ty)| *ty == expected)
            .map(|(name, _)| {
                Completion::new(
                    CompletionKind::Expression,
                    name,
                    "Option binding",
                    range.clone(),
                )
            })
            .collect()
    }

    fn bindings(&self) -> Vec<Completion> {
        let range = self.word(|c| c.is_ascii_alphanumeric() || c == '_');
        let prefix = &self.source[range.start..self.offset];
        let mut items = Vec::new();
        let mut add = |name: &str, detail: &str, function: Option<&str>| {
            if name.is_empty() || !name.starts_with(prefix) {
                return;
            }
            let mut item = Completion::new(CompletionKind::Expression, name, detail, range.clone());
            if let Some(header) = function {
                call(&mut item, header, &self.source[range.end..]);
            }
            items.push(item);
        };
        for (kind, header, active, _) in self.headers() {
            match (kind, active) {
                ("let", false) => add(identifier(header), "Binding", None),
                ("fn", false) => add(identifier(header), "Function", Some(header)),
                ("fn" | "define", true) => {
                    for arg in params(header) {
                        add(arg, "Parameter", None);
                    }
                }
                ("for", true) => add(identifier(header), "Loop variable", None),
                _ => {}
            }
        }
        items.reverse();
        items
    }

    pub(super) fn math_parameters(&self, command: &Command) -> Option<Vec<Completion>> {
        let header = &self.source[command.arguments.clone()?];
        let word = self.word(|c| c.is_ascii_alphanumeric() || c == '_');
        if !self.source[..word.start].ends_with("${") {
            return None;
        }
        let prefix = &self.source[word.start..self.offset];
        Some(
            params(header)
                .filter(|p| p.starts_with(prefix))
                .map(|p| {
                    Completion::new(
                        CompletionKind::Expression,
                        p,
                        "Math parameter",
                        word.clone(),
                    )
                })
                .collect(),
        )
    }

    fn properties(&self, cmd: &Command, field: &str) -> Option<Vec<Completion>> {
        let header = &self.source[cmd.arguments.clone()?];
        let target = match self.name(cmd) {
            "template" => "page",
            "master" => "pagebreak",
            _ => header
                .split_once(" for ")
                .and_then(|(_, part)| part.split_whitespace().next())
                .or_else(|| {
                    let (_, base) = header.split_once(" extends ")?;
                    self.style_targets(false, None).get(base.trim()).copied()
                })
                .unwrap_or("paragraph")
                .trim_start_matches('@'),
        };
        let spec = notum_schema::command(target)?;
        let page = target == "page";
        let master = self.name(cmd) == "master";
        let mut fields = spec.arguments.iter().collect::<Vec<_>>();
        if page {
            fields.extend(notum_schema::command("pagebreak")?.arguments);
        }
        if page || master {
            fields.push(notum_schema::command("grid")?.option("regions")?);
        }
        let word = self.word(|c| c.is_ascii_alphanumeric() || c == '_');
        let prefix = &self.source[word.start..self.offset];
        if let Some((key, raw)) = field.split_once(':') {
            let key = key.trim();
            if key == "paragraph" && page {
                return Some(self.styles(Some("paragraph")));
            }
            let arg = fields.iter().find(|a| a.name == key)?;
            let start = self.offset - raw.trim_start().len();
            return Some(self.values(cmd, arg, start..word.end));
        }
        let mut items = vec![];
        let mut add = |name: &str, detail: &str| {
            if name.starts_with(prefix) {
                let mut value = Completion::new(CompletionKind::Option, name, detail, word.clone());
                if !self.source[word.end..].trim_start().starts_with(':') {
                    value.insert_text.push_str(": ");
                }
                items.push(value);
            }
        };
        for arg in fields {
            if !matches!(
                arg.name,
                "id" | "source" | "caption" | "data" | "alt" | "master" | "template" | "style"
            ) {
                add(arg.name, arg.description);
            }
        }
        if page {
            add("paragraph", "Default paragraph style");
        }
        Some(items)
    }

    fn page_placeholders(&self) -> Vec<Completion> {
        let word = self.word(|c| c.is_ascii_alphabetic());
        ["page", "pages"]
            .into_iter()
            .filter(|label| label.starts_with(&self.source[word.start..self.offset]))
            .map(|label| {
                Completion::new(
                    CompletionKind::Expression,
                    label,
                    "Running page number or total",
                    word.clone(),
                )
            })
            .collect()
    }

    pub(super) fn program(
        &self,
        token: &Token,
        command: Option<&Command>,
    ) -> Option<Vec<Completion>> {
        if matches!(token.kind, TokenKind::Text | TokenKind::String)
            && let Some((head, body)) = self.source[token.span.start..self.offset].rsplit_once("${")
            && (head.len() - head.trim_end_matches('\\').len()).is_multiple_of(2)
            && delimiter(body, b'}').is_none()
        {
            let mut values = self.bindings();
            if token.kind == TokenKind::String
                && let Some(cmd) = command
                && cmd.args.iter().any(|arg| {
                    covers(&arg.value, self.offset)
                        && arg.name.as_ref().is_some_and(|key| {
                            matches!(&self.source[key.clone()], "footer" | "header")
                        })
                })
            {
                values.extend(self.page_placeholders());
            }
            return Some(values);
        }
        let cmd = command?;
        let name = self.name(cmd);
        if matches!(name, "template" | "style" | "master" | "theme")
            && let Some(body) = &cmd.body
            && covers(body, self.offset)
        {
            if name == "theme" {
                return Some(self.theme(cmd, &self.source[body.start..self.offset]));
            }
            let field = notum_syntax::program::fields(&self.source[body.start..self.offset], true)
                .last()?;
            if let Some((name, value)) = field.split_once(':')
                && matches!(name.trim(), "header" | "footer")
                && let Some((_, suffix)) = value.rsplit_once("${")
                && suffix.chars().all(|c| c.is_ascii_alphabetic())
            {
                return Some(self.page_placeholders());
            }
            if name == "style" && !cmd.args.is_empty() {
                return Some(self.visual_properties(cmd, "", field, true));
            }
            return self.properties(cmd, field);
        }
        let range = cmd.arguments.as_ref()?;
        if !covers(range, self.offset) {
            return None;
        }
        let before = &self.source[range.start..self.offset];
        match name {
            "if" => Some(self.bindings()),
            "fn" | "let" if before.contains('=') => Some(self.bindings()),
            "for" if before.split_whitespace().nth(1) == Some("in") => Some(self.bindings()),
            "style" if before.contains(" for ") && !before.contains(" extends ") => {
                let word = self.word(|c| c.is_ascii_alphabetic());
                Some(
                    notum_schema::commands(notum_schema::Context::Document)
                        .filter(|c| {
                            c.option("style").is_some()
                                && !matches!(c.name, "bibliography" | "with")
                                && c.name.starts_with(&self.source[word.start..self.offset])
                        })
                        .map(|c| {
                            Completion::new(
                                CompletionKind::Value,
                                c.name,
                                "Style target",
                                word.clone(),
                            )
                        })
                        .collect(),
                )
            }
            "style" | "template" | "master"
                if before.split_whitespace().any(|s| s == "extends") =>
            {
                let target = if name == "master" {
                    Some("master")
                } else if name == "template" {
                    Some("page")
                } else {
                    before
                        .split_once(" for ")
                        .and_then(|(_, t)| t.split_whitespace().next())
                        .map(|t| t.trim_start_matches('@'))
                };
                Some(self.styles(target))
            }
            _ if notum_schema::command(name).is_none()
                && self.headers().any(|(kind, header, active, _)| {
                    kind == "define" && !active && identifier(header) == name
                }) =>
            {
                Some(self.bindings())
            }
            _ => None,
        }
    }
}

/// Documentation for a command under the pointer, including a bounded
/// excerpt of a local component definition when one is visible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandHelp {
    pub signature: String,
    pub description: String,
    pub body: Option<String>,
}

/// Look up a command name at an original UTF-8 byte offset in this revision.
/// Use the same scope rules as completion, without expanding or reading files.
pub fn command_help(
    analysis: &notum_analysis::Analysis,
    file: notum_diagnostics::FileId,
    offset: usize,
) -> Option<CommandHelp> {
    let source = analysis.files.source(file)?;
    let tree = analysis.trees.get(file.0)?;
    let cmd = tree.command_at(offset)?;
    if !(cmd.span.start..cmd.name.end).contains(&offset) || !source.is_char_boundary(offset) {
        return None;
    }
    let query = Query {
        analysis,
        file,
        offset,
        source,
        tree,
    };
    let name = query.name(cmd);
    let definition = query
        .headers()
        .filter(|(kind, header, active, _)| {
            *kind == "define" && !active && identifier(header) == name
        })
        .last();
    if let Some((_, header, _, def)) = definition {
        let excerpt = |s: &str| {
            let mut chars = s.chars();
            let prefix = chars.by_ref().take(120).collect::<String>();
            let mut label = prefix.split_whitespace().collect::<Vec<_>>().join(" ");
            if chars.next().is_some() {
                label.push('…');
            }
            label
        };
        let pos =
            analysis
                .files
                .position(file, def.span.start, notum_diagnostics::Encoding::Utf8)?;
        return Some(CommandHelp {
            signature: format!("@{}", excerpt(header)),
            description: format!("Component defined on line {}", pos.line + 1),
            body: def.body.as_ref().map(|span| excerpt(&source[span.clone()])),
        });
    }
    let context = query.context(query.parent(cmd), cmd.span.start);
    let spec = notum_schema::lookup(context, name).or_else(|| notum_schema::command(name))?;
    Some(CommandHelp {
        signature: format!("@{name}"),
        description: spec.description.into(),
        body: None,
    })
}

#[cfg(test)]
mod help_tests {
    use super::command_help;
    use notum_diagnostics::FileId;

    #[test]
    fn component_help_obeys_local_scope_and_ignores_literal_code() {
        let text = "@define name(text: string) { Outer }\n@box {\n@define name(text: string) { Inner }\n@name(\"a\")\n}\n@name(\"b\")\n~~~notum\n@name(\"c\")\n~~~";
        let analysis = notum_analysis::analyze(text);
        let bodies = text
            .match_indices("@name")
            .map(|(at, _)| command_help(&analysis, FileId(0), at).and_then(|h| h.body))
            .collect::<Vec<_>>();
        assert_eq!(bodies, [Some("Inner".into()), Some("Outer".into()), None]);
    }
}
