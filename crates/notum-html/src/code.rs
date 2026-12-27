//! Framed, numbered or highlighted source. Numbers come from a CSS counter, so
//! selecting and copying a sample returns only its text.
use super::{Result, esc};
use notum_parser::{Block, CodeStyle};
use notum_syntax::highlight;
use std::fmt::Write;

/// Added to the page only when a block uses these rules.
pub(super) const CSS: &str = "pre.listing{background:none;padding:0;tab-size:4}\
pre.framed{padding:.5rem .75rem;border:1px solid;border-left-width:4px}\
pre.numbered{counter-reset:line}\
pre.numbered .line{display:block;position:relative;padding-left:3.2em;min-height:1.2em}\
pre.numbered .line::before{counter-increment:line;content:counter(line);position:absolute;left:0;width:2em;text-align:right;color:var(--number);user-select:none;-webkit-user-select:none}\n";

fn runs(out: &mut String, text: &str, base: usize, colors: &[highlight::Run]) -> Result<()> {
    let end = base + text.len();
    let mut at = base;
    let first = colors.partition_point(|(run, _)| run.end <= base);
    for (run, ink) in &colors[first..] {
        if run.start >= end {
            break;
        }
        let (from, to) = (run.start.max(at), run.end.min(end));
        if from >= to {
            continue;
        }
        out.push_str(&esc(&text[at - base..from - base]));
        write!(
            out,
            r#"<span style="color:#{:06x}">{}</span>"#,
            ink.rgb(),
            esc(&text[from - base..to - base])
        )?;
        at = to;
    }
    out.push_str(&esc(&text[at - base..]));
    Ok(())
}

pub(super) fn listing(out: &mut String, b: &Block, style: CodeStyle) -> Result<()> {
    let border = style.border.unwrap_or(CodeStyle::BORDER);
    write!(out, r#"<pre id="{}" class="listing"#, esc(&b.id))?;
    if style.frame {
        out.push_str(" framed");
    }
    if style.numbers {
        out.push_str(" numbered");
    }
    write!(out, r#"" style="--number:{border}"#)?;
    if style.frame {
        let fill = style.fill.unwrap_or(CodeStyle::FILL);
        write!(out, ";background:{fill};border-color:{border}")?;
    }
    if let Some(color) = b.color {
        write!(out, ";color:{color}")?;
    }
    out.push_str(r#""><code>"#);
    let colors = if style.highlight {
        highlight::runs(&b.text)
    } else {
        Vec::new()
    };
    let mut offset = 0;
    for (i, line) in b.text.split('\n').enumerate() {
        if style.numbers {
            // Keep the newline inside the line so copied text retains it.
            out.push_str(r#"<span class="line">"#);
            runs(out, line, offset, &colors)?;
            out.push_str("\n</span>");
        } else {
            if i > 0 {
                out.push('\n');
            }
            runs(out, line, offset, &colors)?;
        }
        offset += line.len() + 1;
    }
    out.push_str("</code></pre>");
    Ok(())
}
