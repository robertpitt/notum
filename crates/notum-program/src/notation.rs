//! Named math parameters lower to the same bounded declarations as #1–#9.
use crate::{Command, Engine, Error, Result, signature, source::identifier, span};
impl<'s> Engine<'s> {
    pub(super) fn notation(&mut self, mut input: &'s str) -> Result<()> {
        while let Some((before, tail)) = input.split_once('@') {
            self.copy(before)?;
            let rest = &input[before.len()..];
            let command = identifier(tail);
            let after = tail[command.len()..].trim_start();
            if matches!(command, "define" | "use")
                && let Some(args) = after.strip_prefix('(')
            {
                let end = crate::source::delimiter(args, b')').ok_or_else(|| {
                    Error::new(span(self.source, rest), "missing ) in math declaration")
                })?;
                let header = &rest[..rest.len() - args.len() + end + 1];
                let args = &args[..end];
                let options = crate::options::normalize(
                    command,
                    args,
                    span(self.source, header),
                    &notum_expr::Env::default(),
                    Some("math"),
                )?;
                if options == args {
                    self.copy(header)?;
                } else {
                    self.copy(&rest[..1 + command.len()])?;
                    let outer = self.parent.replace("math");
                    self.write_options(command, header, args, &options)?;
                    self.parent = outer;
                }
                input = &rest[header.len()..];
                continue;
            }
            if command != "define" || !after.starts_with(|c: char| c.is_ascii_alphabetic()) {
                self.copy(&rest[..1])?;
                input = tail;
                continue;
            }
            let cmd = Command::parse(self.source, rest, "define")?;
            let (name, params) = signature(self.source, cmd.args.unwrap())?;
            if params.len() > 9 || params.iter().any(|p| identifier(p) != *p) {
                return Err(Error::new(
                    span(self.source, cmd.raw),
                    "expected up to nine simple mathematical parameters",
                ));
            }
            self.generated("@define(\"", &rest[..7])?;
            self.copy(name)?;
            self.generated(
                &format!("\", args: {}) {{", params.len()),
                cmd.args.unwrap(),
            )?;
            let mut body = cmd.body.unwrap();
            while let Some((text, after)) = body.split_once("${") {
                self.copy(text)?;
                let (param, next) = after.split_once('}').ok_or_else(|| {
                    Error::new(span(self.source, body), "unclosed math parameter")
                })?;
                let marker = &body[text.len()..text.len() + 3 + param.len()];
                let index = params
                    .iter()
                    .position(|p| *p == param.trim())
                    .ok_or_else(|| {
                        Error::new(span(self.source, marker), "unknown math parameter")
                    })?;
                self.generated(&format!("#{}", index + 1), marker)?;
                body = next;
            }
            self.copy(body)?;
            self.copy(&cmd.raw[cmd.raw.len() - 1..])?;
            input = &rest[cmd.raw.len()..];
        }
        self.copy(input)
    }
}
