use super::{Completion, CompletionKind, Query, covers};
use notum_analysis::SymbolKind;
use std::{fmt::Write, sync::LazyLock};

impl Query<'_> {
    fn shorthand_enabled(&self) -> bool {
        // A switch in a completed columns or box body has gone out of scope.
        let commands = &self.tree.commands;
        let end = commands.partition_point(|cmd| cmd.span.start < self.offset);
        commands[..end]
            .iter()
            .rev()
            .find_map(|cmd| {
                if self.name(cmd) != "math" || cmd.span.end > self.offset {
                    return None;
                }
                if let Some(parent) = self.parent(cmd)
                    && !parent.body.as_ref().is_some_and(|r| covers(r, self.offset))
                {
                    return None;
                }
                match self.option(cmd, "shorthand") {
                    Some("off" | "false") => Some(false),
                    Some("on" | "true") => Some(true),
                    _ => None,
                }
            })
            .unwrap_or(true)
    }

    pub(super) fn math(&self) -> Vec<Completion> {
        let word = self.word(|c| c.is_ascii_alphabetic());
        let head = &self.source[..word.start];
        if (head.len() - head.trim_end_matches('\\').len()).is_multiple_of(2) {
            return vec![];
        }
        let prefix = &self.source[word.start..self.offset];
        let has_group = self.source[word.end..].trim_start().starts_with('{');
        let mut items = Vec::new();
        let mut add = |name: &str, arity: usize, detail: &str, kind: CompletionKind| {
            let label = format!("\\{name}");
            let mut item = Completion::new(kind, label, detail, word.start - 1..word.end);
            if !has_group && arity > 0 {
                let mut snippet = item.label.clone();
                for i in 1..=arity.min(9) {
                    let value = match (name, i) {
                        ("frac" | "dfrac" | "tfrac", 1) => "numerator",
                        ("frac" | "dfrac" | "tfrac", 2) => "denominator",
                        ("begin" | "end", _) => "matrix",
                        _ => "x",
                    };
                    let _ = write!(snippet, "{{${{{i}:{value}}}}}");
                }
                snippet.push_str("${0}");
                item.snippet = Some(snippet);
            }
            items.push(item);
        };
        // Narrower definitions shadow earlier declarations and shorthand.
        let mut declarations: Vec<_> = self
            .analysis
            .visible(self.file, self.offset)
            .filter(|s| {
                s.kind == SymbolKind::Math
                    && s.name.starts_with(prefix)
                    && (1..=64).contains(&s.name.len())
                    && s.name.bytes().all(|b| b.is_ascii_alphabetic())
            })
            .collect();
        declarations.sort_by_key(|s| s.scope.as_ref().map_or(usize::MAX, |r| r.range.len()));
        for symbol in declarations {
            let arity = symbol
                .owner
                .as_ref()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            add(
                &symbol.name,
                arity,
                "Document notation",
                CompletionKind::Symbol(SymbolKind::Math),
            );
        }
        for (name, arity) in matching(&BUILTINS, prefix) {
            add(name, arity, "Built-in math command", CompletionKind::Math);
        }
        if self.shorthand_enabled() {
            for (name, arity) in matching(&SHORTHAND, prefix) {
                add(name, arity, "Notum shorthand", CompletionKind::Math);
            }
        }
        items
    }
}

// region:    --- Support

// Only the immutable vocabularies are indexed. Notation definitions and
// shorthand switches depend on the revision and the caret's lexical scope.
type Command = (&'static str, usize);

static BUILTINS: LazyLock<Vec<Command>> = LazyLock::new(|| {
    let mut commands: Vec<_> = notum_math_syntax::builtin_names()
        .map(|name| {
            let arity = match name {
                "frac" | "dfrac" | "tfrac" | "cfrac" | "binom" | "overset" | "underset" => 2,
                "sqrt" | "text" | "operatorname" | "mathrm" | "mathit" | "mathbb" | "mathbf"
                | "mathcal" | "mathfrak" | "mathsf" | "mathtt" | "mathscr" | "hat" | "vec"
                | "bar" | "begin" | "end" => 1,
                _ => 0,
            };
            (name, arity)
        })
        .collect();
    commands.sort_unstable();
    commands.dedup();
    commands
});

static SHORTHAND: LazyLock<Vec<Command>> = LazyLock::new(|| {
    let mut commands: Vec<_> = notum_math_expand::shorthand_commands().collect();
    commands.sort_unstable();
    commands
});

fn matching(commands: &[Command], prefix: &str) -> impl Iterator<Item = Command> {
    let start = commands.partition_point(|(name, _)| *name < prefix);
    commands[start..]
        .iter()
        .copied()
        .take_while(move |(name, _)| name.starts_with(prefix))
}

// endregion: --- Support
