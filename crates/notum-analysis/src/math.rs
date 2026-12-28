//! Replay independent expressions only on a failed revision. Valid documents
//! have already had every formula checked during lowering.
use super::*;
use notum_math_expand::Definitions;
use notum_syntax::TokenKind;

pub(super) fn recover(file: FileId, src: &str, tree: &Tree, errors: &mut Vec<Diagnostic>) {
    let mut defs = Definitions::notum();
    let mut scopes = Vec::new();
    let mut opening = None;
    let mut commands = tree.commands.iter().peekable();
    let mut budget = 16 << 20;
    let mut remaining: usize = 1 << 20;
    for token in &tree.tokens {
        if errors.len() >= 128 || remaining == 0 {
            break;
        }
        while scopes.last().is_some_and(|end| *end <= token.span.start) {
            scopes.pop();
            defs.pop_scope();
        }
        let (span, display) = match token.kind {
            TokenKind::At => {
                let Some(c) = commands.next_if(|c| c.span.start == token.span.start) else {
                    continue;
                };
                match &src[c.name.clone()] {
                    "columns" | "box" | "subfigure" => {
                        if let Some(body) = &c.body {
                            defs.push_scope();
                            scopes.push(body.end)
                        }
                        continue;
                    }
                    "math" => {
                        if let Some(body) = c.body.clone() {
                            if let Err(e) = defs.load(&src[body.clone()]) {
                                let at = body.start + e.offset;
                                let range =
                                    tree.command_at(at).map_or(at..at, |cmd| cmd.name.clone());
                                errors.push(Diagnostic::error("F0503", file, range, e.message));
                            }
                        } else if let Some(v) = symbols::option(c, src, "shorthand") {
                            defs.set_shorthand(&src[v] == "on");
                        }
                        continue;
                    }
                    "equation" => {
                        if let Some(body) = c.body.clone() {
                            (body, true)
                        } else {
                            continue;
                        }
                    }
                    _ => continue,
                }
            }
            TokenKind::Dollar => {
                if let Some(start) = opening.take() {
                    (start..token.span.start, false)
                } else {
                    opening = Some(token.span.end);
                    continue;
                }
            }
            TokenKind::Missing => {
                opening = None;
                continue;
            }
            _ => continue,
        };
        if span.is_empty() || span.len() > 64 << 10 {
            continue;
        }
        let body = &src[span.clone()];
        let equation = match defs.expand_with_budget(body, &mut budget) {
            Ok(value) => value,
            Err(e) => {
                let start = span.start + e.offset;
                let range = tree.token_at(start).map_or(span, |t| t.span.clone());
                errors.push(Diagnostic::error("F0502", file, range, e.message));
                continue;
            }
        };
        // Retry only the failing expression. Mask unrecognised commands
        // in expanded text, keeping byte offsets stable for the source map.
        let mut expression = equation;
        let mut mapping = None;
        for attempt in 0..16 {
            if remaining == 0 || errors.len() >= 128 {
                break;
            }
            remaining = remaining.saturating_sub(body.len().max(expression.len()));
            let parsed = if display {
                notum_math_syntax::display_tree(&expression, 1)
            } else {
                notum_math_syntax::inline_tree(&expression, "1", false)
            };
            let Err(message) = parsed else { break };
            let Some(cmd) = message.strip_prefix("unsupported maths command ") else {
                // A grammar error after substitution may be a cascade.
                if attempt == 0 {
                    errors.push(Diagnostic::error("F0502", file, span.clone(), message));
                }
                break;
            };
            let Some((i, _)) = expression.match_indices(cmd).find(|(i, _)| {
                !expression[i + cmd.len()..].starts_with(|c: char| c.is_ascii_alphabetic())
            }) else {
                errors.push(Diagnostic::error("F0502", file, span.clone(), message));
                break;
            };
            let output = i..i + cmd.len();
            let Ok(mapped) = mapping.get_or_insert_with(|| defs.expand_mapped(body)) else {
                errors.push(Diagnostic::error("F0502", file, span.clone(), message));
                break;
            };
            let r = mapped.original_span(output.clone());
            let at = span.start + r.start..span.start + r.end;
            let mut d = Diagnostic::error("F0502", file, at.clone(), &message);
            if &src[at.clone()] == cmd
                && let Some(word) = cmd.strip_prefix('\\')
            {
                if let Some(body) = notum_math_expand::shorthand_expansion(word) {
                    // A disabled convention may have a paper-specific meaning.
                    // Never autocorrect it to a similarly spelled built-in.
                    d = d.help(format!(
                        "Notum shorthand would expand {cmd} to {body}. Check the intended meaning and declare @define(\"{word}\") inside @math before this use."
                    ));
                } else if let Some(name) =
                    notum_schema::closest(word, notum_math_syntax::builtin_names())
                {
                    d = d.fix(file.span(at), format!("\\{name}"));
                }
            }
            if errors.last().is_none_or(|last| last.primary != d.primary) {
                errors.push(d)
            }
            let mut replacement = String::from("0");
            replacement.extend(std::iter::repeat_n(' ', cmd.len() - 1));
            expression.to_mut().replace_range(output, &replacement);
        }
    }
}
