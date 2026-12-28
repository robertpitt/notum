use super::*;
use std::borrow::Cow;

impl Budget {
    pub(super) fn retain_notation(
        &mut self,
        block: &mut Block,
        body: &str,
        tree: &notum_math_syntax::Tree,
    ) {
        if let Some(source) = self.defs.authored(body, &mut self.notation_remaining) {
            block.math_sources.insert(tree.root().id.clone(), source);
        }
    }

    pub(super) fn equation<'a>(&mut self, body: &'a str) -> Result<Cow<'a, str>> {
        if body.len() > 64 << 10 {
            return Err("equation too large (64 KiB each, 1 MiB total)".into());
        }
        let result = self
            .defs
            .expand_with_budget(body, &mut self.work_remaining)
            .map_err(|e| {
                self.error_position = Some(body.as_ptr() as usize + e.offset);
                e.message
            })?;
        self.maths += body.len().max(result.len());
        if self.maths > 1 << 20 {
            return Err("equation too large (64 KiB each, 1 MiB total)".into());
        }
        Ok(result)
    }

    /// On an unknown control sequence, locate its whole token in the original
    /// expression. Ignore a longer command sharing the same prefix.
    pub(super) fn math_error(&mut self, body: &str, message: String) -> String {
        if let Some(command) = message.strip_prefix("unsupported maths command ")
            && let Ok(mapped) = self.defs.expand_mapped(body)
            && let Some((i, _)) = mapped.text.match_indices(command).find(|(i, _)| {
                !mapped.text[*i + command.len()..].starts_with(|c: char| c.is_ascii_alphabetic())
            })
        {
            self.error_position =
                Some(body.as_ptr() as usize + mapped.original_span(i..i + command.len()).start);
        }
        message
    }

    // A dataset may use its own buffer. Retain the enclosing block location
    // unless the token belongs to this revision.
    pub(super) fn error_at(&self, source: &str) -> Option<usize> {
        self.error_position?
            .checked_sub(source.as_ptr() as usize)
            .filter(|&i| source.is_char_boundary(i))
    }

    pub(super) fn artwork<'a>(&mut self, body: &'a str, limit: usize) -> Result<Cow<'a, str>> {
        if self.defs.is_empty() || !body.contains('$') {
            return Ok(Cow::Borrowed(body));
        }
        let mut out = String::new();
        let mut rest = body;
        while let Some(i) = rest.find(['$', '"']) {
            let quote = rest.as_bytes()[i] as char;
            out.push_str(&rest[..=i]);
            let (part, tail) = rest[i + 1..]
                .split_once(quote)
                .ok_or("unclosed artwork label")?;
            if quote == '$' {
                out.push_str(&self.equation(part)?);
            } else {
                out.push_str(part);
            }
            out.push(quote);
            rest = tail;
        }
        out.push_str(rest);
        if out.len() > limit {
            return Err(format!("expanded artwork exceeds {} KiB", limit / 1024));
        }
        Ok(Cow::Owned(out))
    }
}

// Inline text is resolved after all labels have been collected. Replay the
// same lexical events in block order so a later definition cannot leak back.
#[derive(Clone, Copy)]
pub(super) enum Notation<'a> {
    Shorthand(bool),
    Enter,
    Leave,
    Load(&'a str),
}
impl Notation<'_> {
    pub(super) fn apply(self, budget: &mut Budget) -> Result<()> {
        match self {
            Self::Shorthand(enabled) => budget.defs.set_shorthand(enabled),
            Self::Enter => budget.defs.push_scope(),
            Self::Leave => budget.defs.pop_scope(),
            Self::Load(body) => budget.defs.load(body).map_err(|e| {
                budget.error_position = Some(body.as_ptr() as usize + e.offset);
                e.message
            })?,
        }
        Ok(())
    }
}
impl<'a> Parser<'a> {
    pub(super) fn notation(&mut self, event: Notation<'a>) -> Result<()> {
        event.apply(&mut self.budget)?;
        self.notation.push((self.paper.blocks.len(), event));
        Ok(())
    }
}

pub(super) fn tag(tree: &notum_math_syntax::Tree, args: &mut Args<'_>, n: usize) -> Result<String> {
    let root = tree.root();
    if let Some(tag) = root.attribute("data-tag") {
        if args.options.contains_key("tag") {
            return Err("set the equation tag only once".into());
        }
        if root.attribute("data-tag-star") == Some("true") {
            Ok(tag.to_owned())
        } else {
            Ok(format!("({tag})"))
        }
    } else if let Some(tag) = args.options.remove("tag") {
        let value = quoted(tag)?;
        if !valid_key(value) {
            return Err("expected a short equation tag".into());
        }
        Ok(format!("({value})"))
    } else {
        Ok(format!("({n})"))
    }
}
