//! Scalar substitution. Values never become executable Notum source.
use super::{Engine, Error, Result};
use crate::{
    bindings::expression_error,
    source::{delimiter, span},
};
use notum_expr::{Env, Value};
use std::borrow::Cow;

impl Engine<'_> {
    pub(crate) fn interpolate(
        &mut self,
        env: &Env,
        input: &str,
        quoted: bool,
        option: bool,
    ) -> Result<(String, usize)> {
        let inner = &input[2..];
        let i = delimiter(inner, b'}').ok_or_else(|| {
            Error::new(
                span(self.source, &input[..2]),
                "expected } after expression",
            )
        })?;
        let expr = &inner[..i];
        let len = i + 3;
        let at = span(self.source, &input[..len]);
        self.step(&at)?;
        let value = env
            .eval_with_budget(expr, &mut self.work)
            .map_err(|err| expression_error(self.source, expr, err))?;
        let rendered = value
            .render()
            .map_err(|err| Error::new(at.clone(), err.message))?;
        self.charge(rendered.len(), &at)?;
        if matches!(value, Value::String(_))
            && (rendered.contains(['"', '\n', '\r', '\0'])
                || (!quoted
                    && (rendered.contains(['@', '{', '}', '\\', '$'])
                        || (option && rendered.contains([',', '(', ')', ':', ';'])))))
        {
            return Err(Error::new(
                at,
                "interpolation would introduce markup or change the surrounding syntax",
            ));
        }
        Ok((rendered, len))
    }

    pub(crate) fn options<'s>(&mut self, env: &Env, raw: &'s str) -> Result<Cow<'s, str>> {
        if !raw.contains("${") {
            return Ok(Cow::Borrowed(raw));
        }
        let mut quoted = false;
        let mut running = false;
        let mut out = String::new();
        let mut rest = raw;
        while let Some(i) = rest.find("${") {
            let prefix = &rest[..i];
            for (i, _) in prefix.match_indices('"') {
                quoted = !quoted;
                running = quoted
                    && prefix[..i].trim_end().strip_suffix(':').is_some_and(|key| {
                        matches!(
                            key.trim_end()
                                .rsplit(|c: char| !c.is_alphanumeric() && c != '_')
                                .next(),
                            Some(
                                "header"
                                    | "footer"
                                    | "header_left"
                                    | "header_center"
                                    | "header_right"
                                    | "footer_left"
                                    | "footer_center"
                                    | "footer_right"
                            )
                        )
                    });
            }
            out.push_str(prefix);
            // Page totals are known only after pagination. Keep the old
            // running-text tokens for layout, never evaluate them as bindings.
            if running
                && let Some(page) = ["${page}", "${pages}"]
                    .into_iter()
                    .find(|v| rest[i..].starts_with(v))
            {
                out.push_str(&page[1..]);
                rest = &rest[i + page.len()..];
                continue;
            }
            if let Some(len) = notum_syntax::program::grouped_math(&rest[i..]) {
                out.push_str(&rest[i..i + len]);
                rest = &rest[i + len..];
                continue;
            }
            let (value, len) = self.interpolate(env, &rest[i..], quoted, true)?;
            out.push_str(&value);
            if out.len() > 65536 {
                return Err(Error::new(
                    span(self.source, raw),
                    "interpolated options exceed 64 KiB",
                ));
            }
            rest = &rest[i + len..];
        }
        out.push_str(rest);
        Ok(Cow::Owned(out))
    }
}
