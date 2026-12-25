//! Editor queries for ordinary property headers and nested theme defaults.
use super::{Completion, CompletionKind, Query};
use notum_schema::{Context, commands, theme_role, visual_field};
use notum_syntax::{Command, program::theme_cursor};

impl Query<'_> {
    pub(super) fn visual_properties(
        &self,
        cmd: &Command,
        role: &str,
        field: &str,
        reusable: bool,
    ) -> Vec<Completion> {
        let word = self.word(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        let prefix = &self.source[word.start..self.offset];
        let suffix = self.source[word.end..].trim_start();
        let mut out = Vec::new();
        if !reusable {
            let children = match role {
                "" => notum_schema::THEME_ROLES.to_vec(),
                "graph" => vec!["node", "edge"],
                "table" => vec!["header", "cell"],
                "chart" | "plot" | "draw" => commands(notum_analysis::context(Some(role), true))
                    .filter(|s| {
                        theme_role(&format!("{role}.{}", s.name)).is_some()
                            && s.arguments
                                .iter()
                                .any(|a| a.position.is_none() && visual_field(a.name).is_some())
                    })
                    .map(|s| s.name)
                    .collect(),
                _ => vec![],
            };
            if !field.contains(':') {
                for child in children.into_iter().filter(|s| s.starts_with(prefix)) {
                    let mut item =
                        Completion::new(CompletionKind::Option, child, "Theme role", word.clone());
                    if !suffix.starts_with('{') {
                        item.insert_text.push_str(" { }");
                        item.snippet = Some(format!("{child} {{ ${{0}} }}"));
                    }
                    out.push(item);
                }
            }
        }
        let spec = if reusable {
            notum_schema::lookup(Context::Document, "with")
        } else {
            theme_role(role)
        };
        let Some(spec) = spec else { return out };
        if let Some((key, value)) = field.split_once(':') {
            if let Some(arg) = spec
                .option(key.trim())
                .filter(|a| a.position.is_none() && visual_field(a.name).is_some())
            {
                let start = self.offset - value.trim_start().len();
                return self.values(cmd, arg, start..word.end);
            }
            return vec![];
        }
        for arg in spec.arguments {
            if !arg.name.starts_with(prefix)
                || arg.position.is_some()
                || visual_field(arg.name).is_none()
            {
                continue;
            }
            let mut item = Completion::new(
                CompletionKind::Option,
                arg.name,
                arg.description,
                word.clone(),
            );
            if !suffix.starts_with(':') {
                item.insert_text.push_str(": ")
            }
            out.push(item);
        }
        out
    }

    pub(super) fn theme(&self, cmd: &Command, prefix: &str) -> Vec<Completion> {
        let Some((path, field)) = theme_cursor(prefix) else {
            return vec![];
        };
        self.visual_properties(cmd, &path, field, false)
    }
}
