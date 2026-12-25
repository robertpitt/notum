//! Memoize only unpositioned, context-free prose. Pagination, block identities,
//! diagnostics and links must follow the current document even on a cache hit.
use super::{Block, Fonts, Inline, InlineKind, Result, Row, compose, words::Flow};
use notum_fonts::GlyphSet;
use std::{collections::HashMap, sync::Arc, time::Duration};

const MAX_PAYLOAD: usize = 32 << 20;
const MAX_ENTRIES: usize = 4096;

/// Activity of the line-layout cache, separate from shaping and raster reuse.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ParagraphStats {
    /// Display placements reused by the editor, independent of prose hits.
    pub math_hits: usize,
    pub math_misses: usize,
    /// Time to prepare body rows after loading fonts and resolving citations.
    pub composition: Duration,
    /// Time to paginate rows, add margin furniture and locate block targets.
    pub pagination: Duration,
    /// Time to assemble page metadata, headers, footers and standalone SVGs.
    pub svg: Duration,
    pub reused: usize,
    pub retained: usize,
    pub payload_bytes: usize,
}

#[derive(PartialEq, Eq, Hash)]
struct Style {
    theme: super::Theme,
    text_align: Option<notum_parser::TextAlign>,
    indent: bool,
    leading: Option<u64>,
    width: u64,
    grid: Option<u64>,
    face: Option<usize>,
    color: Option<notum_parser::Rgb>,
    space_after: Option<u64>,
    language: Option<Box<str>>,
    optical_limit: u64,
    hyphenate: bool,
}

struct Paragraph {
    glyphs: GlyphSet,
    lines: Box<[Row]>,
}

/// Bounded, in-memory line layouts for one successful revision. Contents
/// are private so callers cannot inject fragments into the trusted SVG path.
#[derive(Default)]
pub struct ParagraphCache {
    pub(super) math: Option<notum_math::Engine>,
    entries: HashMap<Style, HashMap<Box<str>, Arc<Paragraph>>>,
    pub(super) stats: ParagraphStats,
}

impl ParagraphCache {
    pub fn stats(&self) -> ParagraphStats {
        self.stats
    }

    fn retain(&mut self, style: Style, text: &str, paragraph: Arc<Paragraph>) {
        if self.stats.retained >= MAX_ENTRIES {
            return;
        }
        let bytes = text.len()
            + style.language.as_deref().map_or(0, str::len)
            + paragraph.glyphs.payload_bytes()
            + std::mem::size_of_val(&*paragraph.lines)
            + paragraph
                .lines
                .iter()
                .map(|r| r.id.capacity() + r.kind.capacity() + r.text.capacity() + r.svg.len())
                .sum::<usize>();
        if bytes > MAX_PAYLOAD - self.stats.payload_bytes {
            return;
        }
        let entries = self.entries.entry(style).or_default();
        if !entries.contains_key(text) {
            entries.insert(text.into(), paragraph);
            self.stats.payload_bytes += bytes;
            self.stats.retained += 1;
        }
    }
}

#[derive(Default)]
pub(super) struct Reflow<'a> {
    pub prior: Option<&'a ParagraphCache>,
    pub next: ParagraphCache,
}

impl Reflow<'_> {
    pub fn append_paragraph(
        &mut self,
        block: &Block,
        width: f64,
        style: &Inline<'_>,
        fonts: &mut Fonts<'_>,
        flow: &mut Flow<'_>,
        body: &mut Vec<Row>,
    ) -> Result<bool> {
        let Some(prior) = self.prior else {
            return Ok(false);
        };
        if block.kind != "p"
            || block.size_pt.is_some()
            || block.face.is_some()
            || block.span_all
            || !block.prefix.is_empty()
            || style.note.is_some()
            || style.dropcap.is_some()
            || block.inlines.len() != 1
        {
            return Ok(false);
        }
        let InlineKind::Text(text) = &block.inlines[0].kind else {
            return Ok(false);
        };
        // Short runs cost little to break. Avoid retaining huge special cases.
        if !(80..=16_384).contains(&text.len()) {
            return Ok(false);
        }
        let key = Style {
            theme: style.theme,
            text_align: style.text_align,
            indent: style.indent,
            leading: style.leading_pt.map(f64::to_bits),
            width: width.to_bits(),
            grid: style.grid.map(f64::to_bits),
            face: style.face,
            color: style.color,
            space_after: style.space_after_pt.map(f64::to_bits),
            language: style.language.map(Into::into),
            optical_limit: style.optical_limit.to_bits(),
            hyphenate: style.dictionary.is_some(),
        };
        if let Some(cached) = prior.entries.get(&key).and_then(|m| m.get(text.as_str()))
            && fonts.restore_outlines(&cached.glyphs)
        {
            body.extend(cached.lines.iter().map(|line| {
                let mut current = line.clone();
                if current.id != block.id {
                    current.id.clone_from(&block.id);
                }
                current
            }));
            self.next.stats.reused += 1;
            self.next.retain(key, text, Arc::clone(cached));
            return Ok(true);
        }
        let words = flow.words(block)?;
        let (rows, glyphs) = fonts
            .capture_outlines(|fonts| compose(fonts, &block.id, &block.kind, words, width, style));
        let rows = rows?;
        self.next.retain(
            key,
            text,
            Arc::new(Paragraph {
                glyphs,
                lines: rows.clone().into_boxed_slice(),
            }),
        );
        body.extend(rows);
        Ok(true)
    }
}
