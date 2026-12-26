//! Memoize unpositioned, context-free rows. Pagination, block identities,
//! diagnostics and links must follow the current document even on a cache hit.
use super::{Block, Fonts, Inline, InlineKind, Result, Row, compose, words::Flow};
use notum_fonts::GlyphSet;
mod fragments;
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
    /// Plain paragraphs reused before word preparation.
    pub reused: usize,
    /// Distinct plain paragraphs retained before word preparation.
    pub retained: usize,
    /// Combined payload of plain paragraphs and resolved fragments.
    pub payload_bytes: usize,
}

#[derive(PartialEq, Eq, Hash)]
struct Style {
    size: Option<u64>,
    link_color: Option<notum_parser::Rgb>,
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

impl Style {
    fn new(style: &Inline<'_>, width: f64) -> Self {
        Self {
            size: style.size_pt.map(f64::to_bits),
            link_color: style.link_color,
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
            hyphenate: style.hyphenate,
        }
    }
}

struct Paragraph {
    glyphs: GlyphSet,
    lines: Box<[Row]>,
}

impl Paragraph {
    fn payload(&self) -> usize {
        fn strings(r: &Row) -> usize {
            r.id.capacity()
                + r.kind.capacity()
                + r.text.capacity()
                + r.links.capacity() * size_of::<String>()
                + r.links.iter().map(String::capacity).sum::<usize>()
                + r.alt.as_ref().map_or(0, String::capacity)
                + r.language.as_ref().map_or(0, String::capacity)
        }
        // The repeated table header is a single extra row sharing the first SVG.
        let header = self.lines.iter().find_map(|r| r.repeat.as_deref());
        self.glyphs.payload_bytes()
            + std::mem::size_of_val(&*self.lines)
            + self
                .lines
                .iter()
                .map(|r| strings(r) + r.svg.len())
                .sum::<usize>()
            + header.map_or(0, |r| size_of::<Row>() + strings(r))
    }
}

/// Bounded, in-memory line layouts for one successful revision. Contents
/// are private so callers cannot inject fragments into the trusted SVG path.
#[derive(Default)]
pub struct ParagraphCache {
    pub(super) math: Option<notum_math::Engine>,
    fragments: HashMap<(Style, Vec<u8>), Arc<Paragraph>>,
    entries: HashMap<Style, HashMap<Box<str>, Arc<Paragraph>>>,
    pub(super) stats: ParagraphStats,
}

impl ParagraphCache {
    pub fn stats(&self) -> ParagraphStats {
        self.stats
    }

    fn retain(&mut self, style: Style, text: &str, paragraph: Arc<Paragraph>) {
        if self.stats.retained + self.fragments.len() >= MAX_ENTRIES {
            return;
        }
        let bytes =
            text.len() + style.language.as_deref().map_or(0, str::len) + paragraph.payload();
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
    pub same_math: bool,
    pub prior: Option<&'a ParagraphCache>,
    pub next: ParagraphCache,
}

impl Reflow<'_> {
    /// Resolve references and counters before lookup. Only the unpositioned
    /// lines and font dependencies survive, never a previous source location.
    pub fn fragment(
        &mut self,
        block: &Block,
        width: f64,
        style: &Inline<'_>,
        fonts: &mut Fonts<'_>,
        words: Vec<super::Word<'_>>,
        figure: Option<(&super::Resources, f64)>,
    ) -> Result<Vec<Row>> {
        let remaining = MAX_PAYLOAD - self.next.stats.payload_bytes;
        let key = self
            .prior
            .filter(|_| {
                // Once nearly full, avoid preparing keys for every remaining block.
                remaining >= 4096
                    && self.next.stats.retained + self.next.fragments.len() < MAX_ENTRIES
            })
            .and_then(|_| fragments::key(block, style, &words, figure));
        let build = |fonts: &mut Fonts<'_>| match figure {
            Some((resources, height)) => {
                super::diagram(fonts, block, words, resources, width, style, height)
                    .map(|row| vec![row])
            }
            None if block.kind == "table" => super::table::rows(fonts, block, words, width, style),
            None => compose(fonts, &block.id, &block.kind, words, width, style),
        };
        let Some(bytes) = key else {
            return build(fonts);
        };
        let key = (Style::new(style, width), bytes);
        let cached = self
            .prior
            .filter(|_| self.same_math)
            .and_then(|old| old.fragments.get(&key))
            .filter(|entry| fonts.restore_outlines(&entry.glyphs));
        let (rows, entry) = if let Some(entry) = cached {
            (entry.lines.to_vec(), Arc::clone(entry))
        } else {
            let (rows, glyphs) = fonts.capture_outlines(build);
            let rows = rows?;
            // A single illustration should not evict hundreds of paragraphs.
            if rows.iter().map(|line| line.svg.len()).sum::<usize>() > remaining.min(512 << 10) {
                return Ok(rows);
            }
            let mut lines = rows.clone().into_boxed_slice();
            for line in &mut lines {
                // Print passes do not use this cache.
                line.ink = Default::default();
            }
            (rows, Arc::new(Paragraph { glyphs, lines }))
        };
        let bytes =
            key.1.capacity() + key.0.language.as_deref().map_or(0, str::len) + entry.payload();
        if bytes <= remaining {
            self.next.fragments.insert(key, entry);
            self.next.stats.payload_bytes += bytes;
        }
        Ok(rows)
    }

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
        let key = Style::new(style, width);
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
