//! A segment consists of an operator and its operand, or an indivisible run.
//! Line starts omit the preceding glue but never remove mathematical nodes.
use super::*;

#[derive(Default)]
struct Segment {
    before: f64,
    penalty: f64,
    body: Frame,
}

// Minimise the number of lines first, then squared slack and break penalties.
// Bound the search for pathological manuscripts with thousands of operators.
fn choose(segments: &[Segment], width: f64) -> Result<Vec<usize>> {
    let n = segments.len();
    let mut best = vec![(usize::MAX, f64::INFINITY); n + 1];
    best[n] = (0, 0.);
    let mut next = vec![0; n];
    for i in (0..n).rev() {
        let mut used = 0.;
        for j in i..n.min(i + 256) {
            let s = &segments[j];
            if i != j {
                used += s.before;
            }
            used += s.body.w;
            if used > width {
                break;
            }
            let rest = best[j + 1];
            let cost = (
                1 + rest.0,
                rest.1
                    + ((width - used) / width).powi(2)
                    + segments.get(j + 1).map_or(0., |s| s.penalty),
            );
            if cost < best[i] {
                best[i] = cost;
                next[i] = j + 1;
            }
        }
        if next[i] == 0 {
            return Err(crate::TooWide.into());
        }
    }
    Ok(next)
}

impl Engine<'_> {
    pub(super) fn break_display(&mut self, root: Elem, width: f64) -> Result<Frame> {
        let args = children(root);
        // Only alignments may wrap inside cells. Matrices are indivisible.
        if let [only] = args.as_slice() {
            if only.has_tag_name("mtable") {
                return Ok(self.table(only, 0, Some(width))?.mark(only).mark(root));
            }
            if only.has_tag_name("mstyle")
                && matches!(only.attribute("scriptlevel"), None | Some("0"))
                && only.attribute("mathvariant").is_none()
            {
                let level = u8::from(only.attribute("displaystyle") == Some("false"));
                if only.attribute("mathsize") == Some("90%") {
                    self.em *= 0.9;
                }
                return Ok(self.break_row(only, width, level, false)?.mark(root));
            }
        }
        self.break_row(root, width, 0, false)
    }

    pub(super) fn break_row(
        &mut self,
        root: Elem,
        width: f64,
        level: u8,
        align_left: bool,
    ) -> Result<Frame> {
        let args = children(root);
        // Grouping braces and explicit display style often surround the
        // entire right-hand side. Keep both wrappers in the placement map.
        if let [only] = args.as_slice() {
            if only.has_tag_name("mrow") && only.attributes.is_empty() {
                return Ok(self.break_row(only, width, level, align_left)?.mark(root));
            }
            if only.has_tag_name("mstyle")
                && only.attribute("scriptlevel") == Some("0")
                && only.attribute("mathvariant").is_none()
            {
                let level = u8::from(only.attribute("displaystyle") == Some("false"));
                return Ok(self.break_row(only, width, level, align_left)?.mark(root));
            }
        }
        let em = self.size(level);
        let mut segments = vec![];
        let mut current = Segment::default();
        let mut depth = 0usize;
        let mut previous = None;
        let mut bar = None;
        let mut after_gap = false;
        for (i, (&n, pad)) in args.iter().zip(spacing(&args, level, em)).enumerate() {
            let class = classify(n);
            let mut item = self.layout(n, level)?;
            // Scalable fences already live inside one mrow. Respect literal
            // delimiter pairs too, even when a superscript follows the close.
            match class {
                Atom::Open => depth += 1,
                Atom::Close => depth = depth.saturating_sub(1),
                _ => {}
            }
            // A conditional bar inside P(A|B) cannot open a top-level fence.
            let symbol = base(n);
            let is_bar =
                depth == 0 && symbol.has_tag_name("mo") && matches!(symbol.text(), Some("|" | "‖"));
            let opens_bar = is_bar && bar.is_none();
            let before_group = args
                .get(i + 1)
                .is_some_and(|next| classify(next) == Atom::Open);
            let wide_gap = class == Atom::Space
                && (item.w >= em * 0.75 || (before_group && item.w >= em * 0.25));
            let word_break = i > 0
                && args[i - 1].has_tag_name("mtext")
                && args[i - 1].text().is_some_and(|v| v.ends_with(' '));
            let penalty = match (previous, class) {
                _ if word_break => Some(0.),
                (Some(Atom::Binary | Atom::Relation | Atom::Open | Atom::Prefix), _) => None,
                (_, _) if wide_gap => Some(0.),
                (Some(Atom::Punct), _) => Some(0.02),
                (_, Atom::Relation) => Some(0.04),
                (_, Atom::Binary) => Some(0.12),
                // A product of closed factors may continue on another
                // line. Prefer a relation or explicit operator if available.
                (Some(Atom::Close | Atom::Delimited), Atom::Ordinary | Atom::Delimited)
                    if !is_bar || opens_bar =>
                {
                    Some(0.5)
                }
                _ => None,
            };
            if depth == 0
                && bar.is_none()
                && i > 0
                && (word_break || i + 1 < args.len())
                && !after_gap
                && let Some(penalty) = penalty
            {
                segments.push(std::mem::take(&mut current));
                current.penalty = penalty;
                current.before = pad;
                if wide_gap {
                    current.before += item.w;
                    item = Frame::default().mark(n);
                }
            } else {
                current.body.w += pad;
            }
            current.body.put(item, current.body.w, 0.);
            if is_bar {
                if bar == symbol.text() {
                    bar = None;
                    previous = Some(Atom::Close);
                } else {
                    bar = symbol.text();
                    previous = Some(Atom::Open);
                }
            } else if class != Atom::Space {
                previous = Some(class);
            }
            after_gap = wide_gap;
        }
        segments.push(current);
        let next = choose(&segments, width)?;
        let mut lines = Vec::new();
        let mut line = Frame::default();
        let mut start = 0;
        for (i, seg) in segments.into_iter().enumerate() {
            let pad = if i == start { 0. } else { seg.before };
            line.put(seg.body, line.w + pad, 0.);
            if i + 1 == next[start] {
                lines.push(std::mem::take(&mut line));
                start = i + 1;
            }
        }
        let mut out = Frame {
            w: lines.iter().map(|l| l.w).fold(0., f64::max),
            ..Frame::default()
        };
        for (index, mut line) in lines.into_iter().enumerate() {
            let y = if index == 0 {
                0.
            } else {
                out.down + em * 0.45 + line.up
            };
            line.svg = format!(r#"<g data-math-line="{}">{}</g>"#, index + 1, line.svg);
            if align_left {
                out.put(line, 0., y)
            } else {
                out.center(line, y)
            }
        }
        Ok(out.mark(root))
    }
}
