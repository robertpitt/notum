//! Keep children in document order so numbering, references, citation order and
//! source spans share the ordinary block path. Only layout needs to pack them.
use super::*;
use std::sync::Arc;

fn widths(values: &[(f64, f64)]) -> Result<Arc<[f64]>> {
    let sum = values.iter().map(|(pct, _)| pct).sum::<f64>();
    let shares = values.iter().map(|(_, weight)| weight).sum::<f64>();
    if !shares.is_finite()
        || (shares == 0. && (sum - 100.).abs() > 1e-6)
        || (shares > 0. && sum >= 100.)
    {
        return Err("box widths must total 100% or leave room for automatic widths".into());
    }
    let mut widths = Vec::new();
    for &(pct, weight) in values {
        let fraction = if weight > 0. {
            (weight / shares) * (100. - sum)
        } else {
            pct
        };
        if fraction / 100. <= 0. {
            return Err("box width is too small".into());
        }
        widths.push(fraction / 100.);
    }
    Ok(widths.into())
}

impl<'a> Parser<'a> {
    pub(super) fn container(
        &mut self,
        mut opts: Args<'a>,
        panel: bool,
        inside: bool,
        start: usize,
        line: usize,
    ) -> Result<()> {
        let gap_mm = quantity(opts.take("gap", "4mm"), "mm")?;
        let span = match opts.take("span", "column") {
            "column" => false,
            "all" => true,
            _ => return Err("expected span: all or column".into()),
        };
        let first = self.paper.blocks.len();
        let (parent, caption, number) = if panel {
            let number = self.counts.entry("figure").or_default();
            *number += 1;
            let id = opts.options.remove("id").map(label_key).transpose()?;
            let caption = quoted(opts.take("caption", ""))?;
            (id, caption, *number)
        } else {
            (None, "", 0)
        };
        opts.finish()?;
        self.open_body(if panel { "panel" } else { "row" })?;
        let heading_end = self.source.len() - self.rest.len();
        let mut widths_in = Vec::new();
        let mut tracks = [0u8; 8];
        let mut starts = Vec::new();
        loop {
            self.skip_space();
            if self.rest.starts_with('}') {
                self.advance(1);
                break;
            }
            if widths_in.len() >= 8 {
                return Err("maximum eight boxes in a row".into());
            }
            let box_line = self.line;
            let box_offset = self.source.len() - self.rest.len();
            let wrapped =
                self.rest.starts_with("@box") || panel && self.rest.starts_with("@subfigure");
            let mut args = if wrapped {
                let (_, args) = self.command()?;
                self.open_body("box")?;
                args
            } else if panel && self.rest.starts_with('@') {
                Args::default()
            } else {
                return Err("expected @box or closing brace in row".into());
            };
            let box_end = self.source.len() - self.rest.len();
            let raw = args.take("width", "auto");
            let width = match raw {
                "auto" | "fill" => (0., 1.),
                s if s.ends_with("fr") => (0., quantity(s, "fr")?),
                _ => (quantity(raw, "%")?, 0.),
            };
            if width.0 > 100. || width.0 + width.1 <= 0. {
                return Err("expected a positive box width up to 100% or a positive share".into());
            }
            tracks[widths_in.len()] = if panel {
                1
            } else {
                args.take("tracks", "1")
                    .parse::<u8>()
                    .ok()
                    .filter(|n| (1..=8).contains(n))
                    .ok_or("expected 1 to 8 tracks per box")?
            };
            if tracks.iter().sum::<u8>() > 8 {
                return Err("maximum eight tracks in a row".into());
            }
            let id = if panel {
                args.options.remove("id").map(label_key).transpose()?
            } else {
                None
            };
            let sub = if panel {
                args.options.remove("caption").map(quoted).transpose()?
            } else {
                None
            };
            args.finish()?;
            let box_start = self.paper.blocks.len();
            self.notation(Notation::Enter)?;
            loop {
                self.skip_space();
                if wrapped && self.rest.starts_with('}') {
                    self.advance(1);
                    break;
                }
                if self.rest.is_empty() || self.rest.starts_with('}') {
                    return Err("missing closing brace for box".into());
                }
                if self.paper.blocks.len() >= MAX_BLOCKS {
                    return Err("too many blocks".into());
                }
                self.block(
                    inside,
                    if panel {
                        BlockContext::Panel
                    } else {
                        BlockContext::Box
                    },
                )?;
                if !wrapped {
                    break;
                }
            }
            let blocks = &mut self.paper.blocks[box_start..];
            if blocks.is_empty() {
                return Err("empty box".into());
            }
            if blocks.iter().any(|b| b.span_all) {
                return Err("put span: all on the enclosing row or panel".into());
            }
            if panel {
                let letter = char::from(b'a' + widths_in.len() as u8);
                if !blocks.iter().any(|b| b.kind == "figure") {
                    if !wrapped {
                        return Err("expected a graphic or @box in panel".into());
                    }
                    let index = self.paper.blocks.len();
                    if index >= MAX_BLOCKS {
                        return Err("too many blocks".into());
                    }
                    let key = id
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("figure-{number}-{letter}"));
                    let node = NodeId(index + 1);
                    let prefix = format!("({letter}) ");
                    self.labels
                        .insert(key.clone(), (node, format!("Figure {number}({letter})")));
                    self.paper.blocks.push(Block {
                        kind: "subcaption".into(),
                        node,
                        line: Some(box_line),
                        span: box_offset..box_end,
                        id: key,
                        authored_label: id.map(str::to_owned),
                        text: prefix.clone(),
                        prefix,
                        ..Default::default()
                    });
                    self.bodies.push(sub.unwrap_or(""));
                } else {
                    let [child] = blocks else {
                        return Err("expected one graphic per subfigure".into());
                    };

                    // A panel consumes one figure number. Give each child a
                    // stable suffix instead of consuming another top-level number.
                    self.counts.insert("figure", number);
                    if let Some(id) = id {
                        if child.authored_label.is_some() {
                            return Err("set the subfigure id only once".into());
                        }
                        child.authored_label = Some(id.to_owned());
                    }
                    if let Some(sub) = sub {
                        if !self.bodies[box_start].is_empty() {
                            return Err("set the subfigure caption only once".into());
                        }
                        self.bodies[box_start] = sub;
                    }
                    child.id = child
                        .authored_label
                        .clone()
                        .unwrap_or_else(|| format!("figure-{number}-{letter}"));
                    child.text = format!("({letter}) ");
                    child.prefix = child.text.clone();
                    self.labels.insert(
                        child.id.clone(),
                        (child.node, format!("Figure {number}({letter})")),
                    );
                }
            }
            self.notation(Notation::Leave)?;
            widths_in.push(width);
            starts.push(box_start);
        }
        if widths_in.is_empty() || panel && widths_in.len() < 2 {
            return Err(
                "a row requires at least one box and a panel requires at least two subfigures"
                    .into(),
            );
        }
        let widths = widths(&widths_in)?;
        let end = self.paper.blocks.len();
        for (i, index) in starts.iter().enumerate() {
            let next = starts.get(i + 1).copied().unwrap_or(end);
            for b in &mut self.paper.blocks[*index..next] {
                b.container = Some(Container {
                    first,
                    end: end + usize::from(panel),
                    column: Some(i),
                    widths: widths.clone(),
                    tracks,
                    gap_mm,
                    span,
                    panel,
                });
            }
        }
        if panel {
            if end >= MAX_BLOCKS {
                return Err("too many blocks".into());
            }
            let id = parent
                .map(str::to_owned)
                .unwrap_or_else(|| format!("figure-{number}"));
            let prefix = format!("Figure {number}. ");
            let node = NodeId(end + 1);
            self.labels
                .insert(id.clone(), (node, format!("Figure {number}")));
            self.paper.blocks.push(Block {
                id,
                node,
                kind: "panel".into(),
                line: Some(line),
                span: start..heading_end,
                text: prefix.clone(),
                prefix,
                authored_label: parent.map(str::to_owned),
                container: Some(Container {
                    first,
                    end: end + 1,
                    column: None,
                    widths,
                    tracks,
                    gap_mm,
                    span,
                    panel,
                }),
                ..Default::default()
            });
            self.bodies.push(caption);
        }
        Ok(())
    }
}
