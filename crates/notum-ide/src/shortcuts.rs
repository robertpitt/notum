//! Offer shortcuts only at a block boundary or an internal link.
use super::{Completion, CompletionKind, Mode, Query, SymbolKind};

impl Query<'_> {
    pub(super) fn shortcuts(&self, mode: Mode) -> Option<Vec<Completion>> {
        let word = self.word(|c| c.is_ascii_alphanumeric() || "-_.:".contains(c));
        let prefix = &self.source[..word.start];
        let closer = if prefix.ends_with("[#") && !prefix.ends_with("\\[#") {
            Some(']')
        } else if prefix.ends_with("](#") {
            Some(')')
        } else {
            None
        };
        if let Some(closer) = closer {
            let closed = self.source[word.end..].starts_with(closer);
            let mut items = self.symbols(SymbolKind::Label, word, None, false);
            if !closed {
                for item in &mut items {
                    item.insert_text.push(closer);
                }
            }
            return Some(items);
        }
        // An incomplete midword command is plain text in the lossless
        // tree so that email addresses keep working.
        if word.start > 0
            && self.source[..word.start].ends_with('@')
            && self.source[..word.start - 1].ends_with(char::is_alphanumeric)
            && self.source[word.start..self.offset].starts_with("fo")
            && "footnote".starts_with(&self.source[word.start..self.offset])
        {
            let spec = notum_schema::lookup(notum_schema::Context::Inline, "footnote")?;
            let mut item = Completion::new(
                CompletionKind::Command,
                "@footnote",
                spec.description,
                word.start - 1..word.end,
            );
            if !self.source[word.end..].trim_start().starts_with('{') {
                item.snippet = Some(spec.snippet.into());
            }
            return Some(vec![item]);
        }
        let head = if self.source[..self.offset].ends_with('[')
            && !self.source[..self.offset].ends_with("\\[")
        {
            "["
        } else if mode == Mode::Document {
            self.source[..self.offset].rsplit('\n').next()?.trim_start()
        } else {
            return None;
        };
        let code_body = matches!(head, "~~~" | "```")
            && self
                .tree
                .command_at(self.offset)
                .is_some_and(|cmd| self.name(cmd) == "code");
        let (label, detail, snippet) = match head {
            "#" => ("# Heading", "Numbered section", "# ${1:Heading}${0}"),
            "##" => ("## Heading", "Subsection", "## ${1:Heading}${0}"),
            "###" => ("### Heading", "Third-level heading", "### ${1:Heading}${0}"),
            "-" => ("- Item", "Bulleted list", "- ${1:First}\n- ${2:Second}${0}"),
            "+" => ("+ Item", "Bulleted list", "+ ${1:First}\n+ ${2:Second}${0}"),
            "*" => ("* Item", "Bulleted list", "* ${1:First}\n* ${2:Second}${0}"),
            "~~~" => (
                "~~~ Code",
                "Literal code block",
                if code_body {
                    "~~~\n${1:code}\n~~~${0}"
                } else {
                    "~~~${1:rust}\n${2:code}\n~~~${0}"
                },
            ),
            "1." => (
                "1. Item",
                "Numbered list",
                "1. ${1:First}\n2. ${2:Second}${0}",
            ),
            "|" => (
                "| Table |",
                "Pipe table",
                "| ${1:Item} | ${2:Count} |\n| --- | ---: |\n| ${3:Example} | ${4:1} |${0}",
            ),
            "[" => (
                "[Link](https://…)",
                "External link",
                "[${1:Text}](https://${2:example.org})${0}",
            ),
            "```" => (
                "``` Code",
                "Literal code block",
                if code_body {
                    "```\n${1:code}\n```${0}"
                } else {
                    "```${1:rust}\n${2:code}\n```${0}"
                },
            ),
            _ => return None,
        };
        let mut item = Completion::new(
            CompletionKind::Command,
            label,
            detail,
            self.offset - head.len()..self.offset,
        );
        item.snippet = Some(snippet.into());
        item.insert_text = item.expand("").text;
        Some(vec![item])
    }
}
