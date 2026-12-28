//! Exact cache keys for resolved text, figures and tables. Preserve field
//! boundaries and floating-point bits even for complex authored inputs.
use super::super::{Block, Inline, Resources, Word, face_index, words::Insert};
use notum_parser::{CellRun, ColumnWidth, Table};

pub(super) fn key(
    b: &Block,
    style: &Inline<'_>,
    words: &[Word<'_>],
    figure: Option<(&Resources, f64)>,
) -> Option<Vec<u8>> {
    if style.tracks.is_some()
        || style.note.is_some()
        || style.dropcap.is_some()
        || style.reservations.is_some()
        || style.outline
        || style.skip_svg
        || style.list_depth != 0
        || !style.entry_styles.is_empty()
        || b.bleed.is_some()
    {
        return None;
    }
    // Keep the existing word-cache path for short or very large plain blocks.
    if b.kind == "p"
        && b.inlines.len() == 1
        && let notum_parser::InlineKind::Text(text) = &b.inlines[0].kind
        && !(80..=16_384).contains(&text.len())
    {
        return None;
    }
    let mut key = serde_json::to_vec(&(&b.id, &b.kind, b.span_all)).ok()?;
    if let Some((resources, height)) = figure {
        if b.graph.is_none() && b.artwork.is_none() {
            return None;
        }
        serde_json::to_writer(
            &mut key,
            &(
                b.node.0,
                resources.graph(b).is_some(),
                &b.note,
                &b.alt,
                b.max_height_pt.map(f64::to_bits),
                b.graphic_align.map(f64::to_bits),
                height.to_bits(),
                b.artwork.as_ref().map(|a| {
                    (
                        a.high_detail,
                        a.default_theme,
                        a.width.to_bits(),
                        &a.body,
                        a.axes
                            .as_ref()
                            .map(|p| (&p.domain, &p.range, p.grid, p.height_pt.to_bits())),
                    )
                }),
            ),
        )
        .ok()?;
        if let Some(g) = resources.graph(b) {
            // Data-backed graphs must use the resolved nodes and edges.
            let s = &g.style;
            serde_json::to_writer(
                &mut key,
                &(
                    &g.layout,
                    &g.direction,
                    &g.routing,
                    g.spacing.to_bits(),
                    g.width.to_bits(),
                    g.columns,
                    g.data.is_some(),
                    (
                        s.node_padding_pt.map(f64::to_bits),
                        &s.node_shape,
                        &s.node_color,
                        s.node_fill.map(|v| v.0),
                        s.node_stroke.to_bits(),
                        s.edge_color.0,
                        s.edge_stroke.to_bits(),
                    ),
                    g.nodes
                        .iter()
                        .map(|n| {
                            (
                                &n.id,
                                &n.label,
                                &n.shape,
                                &n.color,
                                n.group,
                                n.stroke.to_bits(),
                                n.fill.map(|v| v.0),
                                n.position.map(|(x, y)| (x.to_bits(), y.to_bits())),
                            )
                        })
                        .collect::<Vec<_>>(),
                    g.edges
                        .iter()
                        .map(|e| (e.from, e.to, &e.label, e.directed))
                        .collect::<Vec<_>>(),
                    g.groups
                        .iter()
                        .map(|v| (&v.label, v.parent))
                        .collect::<Vec<_>>(),
                ),
            )
            .ok()?;
        }
    }
    if b.kind == "table" {
        key.extend_from_slice(
            &style
                .table_height
                .unwrap_or_default()
                .to_bits()
                .to_le_bytes(),
        );
        table(&mut key, b.table.as_ref()?).ok()?;
    }
    key.extend_from_slice(&words.len().to_le_bytes());
    for word in words {
        text(&mut key, &word.text);
        key.extend_from_slice(&word.face.unwrap_or(usize::MAX).to_le_bytes());
        key.push(u8::from(word.link.is_some()));
        if let Some(link) = &word.link {
            text(&mut key, link);
        }
        key.extend_from_slice(&word.inserts.len().to_le_bytes());
        for (at, insert) in &word.inserts {
            let Insert::Formula(tree) = insert else {
                return None;
            };
            key.extend_from_slice(&at.to_le_bytes());
            text(&mut key, tree.mathml());
        }
    }
    Some(key)
}

fn text(bytes: &mut Vec<u8>, value: &str) {
    bytes.extend_from_slice(&value.len().to_le_bytes());
    bytes.extend_from_slice(value.as_bytes());
}

fn table(bytes: &mut Vec<u8>, t: &Table) -> serde_json::Result<()> {
    serde_json::to_writer(
        &mut *bytes,
        &(
            &t.rows,
            &t.caption,
            &t.align,
            t.padding_pt.map(f64::to_bits),
            t.rules as u8,
            t.stripe,
            t.shaded_header,
            t.header_fill.map(|v| v.0),
            t.header_color.map(|v| v.0),
            t.header_face.map(face_index),
            t.cell_face.map(face_index),
            t.cell_color.map(|v| v.0),
            t.widths.len(),
            t.cells.len(),
        ),
    )?;
    for width in &t.widths {
        let spec = match *width {
            ColumnWidth::Auto => (0, 0, 0),
            ColumnWidth::Share {
                percent,
                subtract_pt,
            } => (1, percent.to_bits(), subtract_pt.to_bits()),
            ColumnWidth::Percent(p) => (2, p.to_bits(), 0),
            ColumnWidth::Points(p) => (3, p.to_bits(), 0),
        };
        serde_json::to_writer(&mut *bytes, &spec)?;
    }
    for row in &t.cells {
        bytes.extend_from_slice(&row.len().to_le_bytes());
        for cell in row {
            serde_json::to_writer(
                &mut *bytes,
                &(cell.column, cell.columns, cell.rows, cell.runs.len()),
            )?;
            for run in &cell.runs {
                let (kind, value) = match run {
                    CellRun::Text(s) => (0, s.as_str()),
                    CellRun::Strong(s) => (1, s.as_str()),
                    CellRun::Emphasis(s) => (2, s.as_str()),
                    CellRun::Math(tree) => (3, tree.mathml()),
                };
                bytes.push(kind);
                text(bytes, value);
            }
        }
    }
    Ok(())
}
