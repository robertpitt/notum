use super::{FontError, Fonts};
use harfrust::{Direction, Feature, Language, ShapeOptions, UnicodeBuffer};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// Coordinates in points relative to a left-hand baseline. Positive y points up.
/// A ligature or combining sequence can map several bytes to a single glyph.
#[derive(Debug, Clone)]
pub struct Glyph {
    pub face: usize,
    pub id: u16,
    pub source: Range<usize>,
    pub x: f64,
    pub y: f64,
    pub advance: f64,
}

#[derive(Debug)]
pub struct ShapedRun {
    pub glyphs: Vec<Glyph>,
    pub width: f64,
}

impl Fonts<'_> {
    /// Shape a contiguous source slice, retaining absolute UTF-8 byte ranges.
    /// Features are OpenType feature settings such as "liga=0".
    pub fn shape(
        &self,
        font: usize,
        text: &str,
        source_start: usize,
        pt: f64,
        language: Option<&str>,
        features: &[&str],
    ) -> Result<ShapedRun, FontError> {
        if font >= self.faces.len() {
            return Err(FontError::InvalidIndex(font));
        }
        if !pt.is_finite() || pt <= 0. {
            return Err(FontError::InvalidSize);
        }
        if source_start.checked_add(text.len()).is_none() {
            return Err(FontError::InvalidSetting("source range".into()));
        }
        let features = features
            .iter()
            .map(|s| {
                s.parse::<Feature>()
                    .map_err(|_| FontError::InvalidSetting((*s).to_string()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let language = language
            .map(|l| {
                l.parse()
                    .map_err(|_| FontError::InvalidSetting(l.to_string()))
            })
            .transpose()?;
        self.shape_run(font, text, source_start, pt, language.as_ref(), &features)
    }

    pub(super) fn shape_run(
        &self,
        font: usize,
        text: &str,
        source_start: usize,
        pt: f64,
        language: Option<&Language>,
        features: &[Feature],
    ) -> Result<ShapedRun, FontError> {
        let mut width = 0.;
        let mut glyphs = Vec::new();
        let bidi = unicode_bidi::BidiInfo::new(text, None);
        for para in &bidi.paragraphs {
            let (levels, runs) = bidi.visual_runs(para, para.range.clone());
            for run in runs {
                let rtl = levels[run.start].is_rtl();
                let mut chunks: Vec<(usize, Range<usize>)> = Vec::new();
                for (start, cluster) in text[run.clone()].grapheme_indices(true) {
                    let pos = run.start + start;
                    let idx = std::iter::once(font)
                        .chain(3..self.faces.len())
                        .find(|&i| {
                            cluster
                                .chars()
                                .all(|c| self.faces[i].face.glyph_index(c).is_some())
                        })
                        .unwrap_or(font);
                    if let Some((prev, range)) = chunks.last_mut()
                        && *prev == idx
                    {
                        range.end = pos + cluster.len()
                    } else {
                        chunks.push((idx, pos..pos + cluster.len()))
                    }
                }
                if rtl {
                    chunks.reverse()
                }
                for (face, chunk) in chunks {
                    let f = &self.faces[face];
                    let mut buf = UnicodeBuffer::new();
                    buf.push_str(&text[chunk.clone()]);
                    buf.set_direction(if rtl {
                        Direction::RightToLeft
                    } else {
                        Direction::LeftToRight
                    });
                    if let Some(lang) = language {
                        buf.set_language(lang.clone())
                    }
                    buf.guess_segment_properties();
                    let shaped = f.shaper.shape(buf, ShapeOptions::new().features(features));
                    let mut cuts: Vec<_> = shaped
                        .glyph_infos()
                        .iter()
                        .map(|g| chunk.start + g.cluster as usize)
                        .collect();
                    cuts.push(chunk.end);
                    cuts.sort_unstable();
                    cuts.dedup();
                    let scale = pt / f64::from(f.face.units_per_em());
                    for (g, p) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
                        if g.glyph_id == 0 {
                            return Err(FontError::MissingGlyph(text[chunk.clone()].to_owned()));
                        }
                        let start = chunk.start + g.cluster as usize;
                        let end = cuts[cuts.partition_point(|i| *i <= start)];
                        let advance = scale * f64::from(p.x_advance);
                        glyphs.push(Glyph {
                            face,
                            id: g.glyph_id as u16,
                            source: source_start + start..source_start + end,
                            x: width + scale * f64::from(p.x_offset),
                            y: scale * f64::from(p.y_offset),
                            advance,
                        });
                        width += advance;
                    }
                }
            }
        }
        Ok(ShapedRun { glyphs, width })
    }
}

/// Resolve embedding levels before line breaking so wrapped lines, especially
/// those starting with numbers, retain the direction of their paragraph.
pub struct ParagraphOrder {
    levels: Vec<unicode_bidi::Level>,
    rtl: bool,
}

impl ParagraphOrder {
    pub fn new<'a>(words: impl Iterator<Item = &'a str> + Clone) -> Self {
        if words.clone().all(str::is_ascii) {
            return Self {
                levels: Vec::new(),
                rtl: false,
            };
        }
        let words: Vec<_> = words.collect();
        let text = words.join(" ");
        let bidi = unicode_bidi::BidiInfo::new(&text, None);
        let rtl = bidi.paragraphs.first().is_some_and(|p| p.level.is_rtl());
        let mut offset = 0;
        // Separators have their own embedding levels. Dropping the gap
        // between a numeral and Latin text can reverse the two runs.
        let mut levels = Vec::with_capacity(words.len() * 2);
        for word in words {
            if offset != 0 {
                levels.push(bidi.levels[offset - 1]);
            }
            levels.push(
                bidi.levels
                    .get(offset)
                    .copied()
                    .unwrap_or(unicode_bidi::Level::ltr()),
            );
            offset += word.len() + 1;
        }
        Self { levels, rtl }
    }

    #[must_use]
    pub fn rtl(&self) -> bool {
        self.rtl
    }

    /// Indices are relative to the supplied line, in left-to-right paint order.
    #[must_use]
    pub fn line(&self, start: usize, len: usize) -> Vec<usize> {
        let first = start.saturating_mul(2);
        let end = start
            .saturating_add(len)
            .saturating_mul(2)
            .saturating_sub(1);
        if let Some(slice) = self.levels.get(first..end) {
            unicode_bidi::BidiInfo::reorder_visual(slice)
                .into_iter()
                .filter(|i| i % 2 == 0)
                .map(|i| i / 2)
                .collect()
        } else {
            (0..len).collect()
        }
    }
}
