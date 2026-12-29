use super::{Completion, CompletionKind, Query, covers};
use notum_analysis::SymbolKind;
use notum_schema::{ArgumentSpec, Context, ValueType, lookup};
use notum_syntax::Command;
use std::ops::Range;

impl Completion {
    pub(super) fn option(
        name: &str,
        detail: &str,
        range: Range<usize>,
        existing: bool,
        default: Option<&str>,
    ) -> Self {
        let mut item = Self::new(CompletionKind::Option, name, detail, range);
        if !existing {
            item.insert_text.push_str(": ");
            item.snippet = Some(format!(
                "{}${{1:{}}}${{0}}",
                item.insert_text,
                default.unwrap_or("")
            ));
        }
        item
    }
}

impl Query<'_> {
    pub(super) fn arguments(&self, cmd: &Command) -> Vec<Completion> {
        let parent = self.parent(cmd);
        let context = self.context(parent, cmd.span.start);
        let name = self.name(cmd);
        let Some(spec) = lookup(context, name).or_else(|| lookup(Context::Inline, name)) else {
            return vec![];
        };
        // Named maths signatures take author-defined parameters. Only the
        // older parenthesised form accepts the name and args options.
        if context == Context::Math
            && name == "define"
            && !self.source[cmd.name.end..].trim_start().starts_with('(')
        {
            return vec![];
        }
        let mut position = 0;
        let mut existing = false;
        let mut value = self.offset..self.offset;
        for arg in &cmd.args {
            if let Some(key) = &arg.name {
                if covers(key, self.offset) {
                    existing = true;
                    break;
                }
                if key.end < self.offset && self.offset <= arg.value.end {
                    let Some(option) = spec.option(&self.source[key.clone()]) else {
                        return vec![];
                    };
                    if option.name == "for" && name == "style" {
                        let word = self.word(|c| c.is_ascii_alphanumeric() || c == '_');
                        let prefix = &self.source[word.start..self.offset];
                        return notum_schema::commands(Context::Document)
                            .filter(|c| {
                                c.option("style").is_some()
                                    && !matches!(c.name, "bibliography" | "with")
                                    && c.name.starts_with(prefix)
                            })
                            .map(|c| {
                                Completion::new(
                                    CompletionKind::Value,
                                    c.name,
                                    "Style target",
                                    word.clone(),
                                )
                            })
                            .collect();
                    }
                    if option.name == "extends" {
                        let target = match name {
                            "master" => Some("master"),
                            "template" => return self.styles(Some("page")),
                            _ => self.option(cmd, "for"),
                        };
                        return self
                            .matching_styles(target, target.and_then(notum_schema::command));
                    }
                    let start = arg.value.start.min(self.offset);
                    let mut values = self.values(cmd, option, start..arg.value.end);
                    if option.name == "master" {
                        values.extend(self.styles(Some("master")));
                    } else if option.name == "template"
                        || (option.name == "style" && name != "bibliography")
                    {
                        if let Some(dash) = spec.option("dash")
                            && matches!(context, Context::Draw | Context::Plot)
                            && !self.source[start..arg.value.end].starts_with('[')
                        {
                            values.extend(self.values(cmd, dash, start..arg.value.end));
                        }
                        let target = if name == "with" { "paragraph" } else { name };
                        values.extend(self.matching_styles(Some(target), Some(spec)));
                        if matches!(name, "grid" | "columns" | "pagebreak") {
                            values.extend(
                                self.styles(Some("page")).into_iter().filter(|c| {
                                    !matches!(c.label.as_str(), "article" | "article-v1")
                                }),
                            );
                        }
                    }
                    return values;
                }
            } else if covers(&arg.value, self.offset) {
                value = arg.value.clone();
                break;
            } else if arg.value.end < self.offset {
                position += 1;
            }
        }

        // A partially typed name is still parsed as a positional value until
        // the colon arrives. Keep both interpretations available.
        let mut results = Vec::new();
        if !existing && let Some(pos) = spec.positional(position) {
            results = self.values(cmd, pos, value.clone());
        }
        let word = self.word(|c| c.is_ascii_alphanumeric() || c == '_');
        if !existing && !value.is_empty() && word != value {
            return results;
        }
        let prefix = &self.source[word.start..self.offset];
        for option in spec.arguments {
            if option.variadic
                || option.position.is_some_and(|i| i < position)
                || !(option.name.starts_with(prefix)
                    || name == "list" && option.name == "kind" && "type".starts_with(prefix))
                || cmd.args.iter().filter_map(|a| a.name.clone()).any(|r| {
                    spec.option(&self.source[r])
                        .is_some_and(|o| o.name == option.name)
                })
            {
                continue;
            }
            let item = Completion::option(
                option.name,
                option.description,
                word.clone(),
                existing,
                option.default.or_else(|| option.choices().first().copied()),
            );
            if name == "list" && option.name == "kind" && "type".starts_with(prefix) {
                let mut alias = item.clone();
                alias.label = "type".into();
                alias.insert_text = alias.insert_text.replacen("kind", "type", 1);
                alias.snippet = alias.snippet.map(|s| s.replacen("kind", "type", 1));
                results.push(alias);
            }
            if option.name.starts_with(prefix) {
                results.push(item);
            }
        }
        results
    }

    pub(super) fn values(
        &self,
        cmd: &Command,
        arg: &ArgumentSpec,
        range: Range<usize>,
    ) -> Vec<Completion> {
        if self.name(cmd) == "include" {
            return self.literal_values(cmd, arg, range);
        }
        let mut items = self.option_bindings(arg, range.clone());
        items.extend(self.literal_values(cmd, arg, range));
        items
    }

    fn literal_values(
        &self,
        cmd: &Command,
        arg: &ArgumentSpec,
        mut range: Range<usize>,
    ) -> Vec<Completion> {
        use ValueType::*;
        // An unfinished quote can absorb trailing delimiters, other
        // arguments and prose in the recovery tree. Keep them intact.
        if let Some(tail) = self.source[range.clone()].strip_prefix('"')
            && !tail.contains('"')
            && let Some(end) = self.source[self.offset..range.end].find([',', ')', '}', '\n'])
        {
            range.end = self.offset + end;
        }
        let prefix = &self.source[range.start..self.offset];
        match arg.kind {
            Reference => self.symbols(SymbolKind::Label, range, None, prefix.starts_with('"')),
            TrackWidths | TableWidths | RegionList | AlignmentList | FeatureMap => {
                let (example, values): (&str, &[&str]) = match arg.kind {
                    TrackWidths => ("[1fr, 2fr]", &["fr", "%", "fill", "auto"]),
                    TableWidths => (
                        "[auto, 24mm]",
                        &["fr", "%", "mm", "pt", "cm", "in", "px", "fill", "auto"],
                    ),
                    AlignmentList => ("[left, decimal]", &["left", "center", "right", "decimal"]),
                    RegionList => ("[[left, right]]", &[]),
                    _ => (
                        "{liga: true, kern: true}",
                        &["liga", "kern", "true", "false"],
                    ),
                };
                if prefix.trim().is_empty() {
                    return vec![Completion::new(
                        CompletionKind::Value,
                        example,
                        arg.description,
                        range,
                    )];
                }
                let open = if arg.kind == FeatureMap { '{' } else { '[' };
                if !prefix.trim_start().starts_with(open) {
                    return vec![];
                }
                let word = self.word(|c| c.is_ascii_alphabetic() || c == '%');
                values
                    .iter()
                    .filter(|v| v.starts_with(&self.source[word.start..self.offset]))
                    .map(|v| {
                        Completion::new(CompletionKind::Value, *v, arg.description, word.clone())
                    })
                    .collect()
            }
            Dataset => self.symbols(SymbolKind::Dataset, range, None, false),
            DatasetColumn => {
                let owner = self
                    .parent(cmd)
                    .and_then(|parent| self.option(parent, "data"));
                self.symbols(SymbolKind::Column, range, owner, true)
            }
            Node => self.symbols(SymbolKind::Node, range, None, false),
            Point => self.symbols(SymbolKind::Point, range, None, false),
            Expression | Interval => {
                self.expressions(cmd, arg.kind == Interval || arg.name == "baseline")
            }
            MathLabel if prefix.starts_with('$') => self.math(),
            BoxWidth if prefix.is_empty() || prefix.starts_with(char::is_alphabetic) => {
                ["auto", "fill"]
                    .into_iter()
                    .filter(|s| s.starts_with(prefix))
                    .map(|s| {
                        Completion::new(CompletionKind::Value, s, arg.description, range.clone())
                    })
                    .collect()
            }
            _ if !arg.units().is_empty() => {
                let number = prefix.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%');
                if number.parse::<f64>().is_err() {
                    return vec![];
                }
                let unit = range.start + number.len()..range.end;
                arg.units()
                    .iter()
                    .filter(|u| u.starts_with(&prefix[number.len()..]))
                    .map(|u| {
                        Completion::new(CompletionKind::Unit, *u, arg.description, unit.clone())
                    })
                    .collect()
            }
            _ => arg
                .choices()
                .iter()
                .filter(|choice| choice.starts_with(prefix))
                .map(|choice| {
                    let mut item = Completion::new(
                        CompletionKind::Value,
                        *choice,
                        arg.description,
                        range.clone(),
                    );
                    if arg.name == "paper" {
                        item.detail = match notum_schema::paper_size(choice) {
                            Some(size) => format!("{} × {} mm", size.width_mm, size.height_mm),
                            None => "Specify width and height (25–500 mm each)".into(),
                        };
                    }
                    item
                })
                .collect(),
        }
    }

    fn expressions(&self, cmd: &Command, interval: bool) -> Vec<Completion> {
        let word = self.word(|c| c.is_ascii_alphanumeric());
        let prefix = &self.source[word.start..self.offset];
        let variable = if matches!(self.name(cmd), "parametric" | "polar") {
            "t"
        } else {
            "x"
        };
        let mut items = vec![];
        let param = (!interval
            && matches!(self.name(cmd), "area" | "function" | "parametric" | "polar"))
        .then_some(variable);
        for name in notum_schema::PLOT_CONSTANTS.iter().copied().chain(param) {
            if name.starts_with(prefix) {
                items.push(Completion::new(
                    CompletionKind::Expression,
                    name,
                    "Plot expression",
                    word.clone(),
                ));
            }
        }
        for &function in notum_schema::PLOT_FUNCTIONS {
            if function.starts_with(prefix) {
                let mut item = Completion::new(
                    CompletionKind::Expression,
                    function,
                    "Plot function",
                    word.clone(),
                );
                if !self.source[word.end..].starts_with('(') {
                    let argument = param.unwrap_or("1");
                    item.snippet = Some(format!("{function}(${{1:{argument}}})${{0}}"));
                }
                items.push(item);
            }
        }
        items
    }
}
