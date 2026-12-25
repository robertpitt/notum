//! The unit of reuse is one shaped word at its exact size. No paragraph,
//! source offset, destination, colour or page position survives a revision.
use super::{FontError, FontSet, Fonts};
use harfrust::{Feature, Language};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, sync::Arc};

const MAX_WORDS: usize = 8192;
const MAX_PAYLOAD: usize = 4 * 1024 * 1024;

#[derive(Clone, Hash, PartialEq, Eq)]
pub(super) struct Style {
    pub face: usize,
    pub printing: bool,
    pub size: u64,
    pub language: Option<Language>,
}

pub(super) struct Word {
    pub ink: notum_page::Drawing,
    pub width: f64,
    pub svg: Arc<str>,
    // Rebuild just the referenced outlines in the active document.
    pub glyphs: Box<[(usize, u16)]>,
}

/// Unique runs served by the preceding revision, plus fresh calls to the
/// shaper. Repeated words within the current revision do not count as reuse.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShapeStats {
    pub reused: usize,
    pub shaped: usize,
    pub retained: usize,
    pub payload_bytes: usize,
}

/// Bounded cache for one editor. Only results used by the most recent
/// successful layout are retained. It contains no borrowed font data.
#[derive(Default)]
pub struct ShapeCache {
    fingerprint: Option<[u8; 32]>,
    words: HashMap<Style, HashMap<Box<str>, Arc<Word>>>,
    stats: ShapeStats,
}

impl ShapeCache {
    pub fn stats(&self) -> ShapeStats {
        self.stats
    }

    pub(super) fn get(&self, style: &Style, text: &str) -> Option<&Arc<Word>> {
        self.words.get(style)?.get(text)
    }

    pub(super) fn record(&mut self, style: Style, text: &str, word: Arc<Word>, reused: bool) {
        if reused {
            self.stats.reused += 1;
        } else {
            self.stats.shaped += 1;
        }
        let bytes = text.len()
            + style
                .language
                .as_ref()
                .map_or(0, |lang| lang.as_bytes().len())
            + word.svg.len()
            + std::mem::size_of_val(&*word.glyphs);
        if self.stats.retained >= MAX_WORDS || bytes > MAX_PAYLOAD - self.stats.payload_bytes {
            return;
        }
        self.stats.retained += 1;
        self.stats.payload_bytes += bytes;
        self.words
            .entry(style)
            .or_default()
            .insert(text.into(), word);
    }
}

impl FontSet<'_> {
    /// Prepare a run cache keyed by ordered face contents and OpenType
    /// settings. Ordinary builds pass None and skip fingerprinting entirely.
    pub fn cached_session<'s>(
        &'s self,
        previous: Option<&'s ShapeCache>,
        features: &[String],
    ) -> Result<Fonts<'s>, FontError> {
        let mut fonts = self.session()?;
        fonts.set_features(features)?;
        if let Some(old) = previous {
            let mut digest = Sha256::new();
            digest.update(self.fonts.len().to_le_bytes());
            for face in &self.fonts {
                if let Some(index) = super::files::embedded_index(face.bytes) {
                    digest.update([1]);
                    digest.update(index.to_le_bytes());
                } else {
                    digest.update([0]);
                    digest.update(face.bytes.len().to_le_bytes());
                    digest.update(face.bytes);
                }
            }
            for feature in features {
                digest.update(feature.len().to_le_bytes());
                digest.update(feature.as_bytes());
            }
            fonts.current.fingerprint = Some(digest.finalize().into());
            if old.fingerprint == fonts.current.fingerprint {
                fonts.previous = Some(old);
            }
        }
        Ok(fonts)
    }
}

impl Fonts<'_> {
    /// Change global shaping settings. Explicit feature changes invalidate
    /// every word of the preceding style, even if the text is unchanged.
    pub fn set_features(&mut self, features: &[String]) -> Result<(), FontError> {
        let parsed = features
            .iter()
            .map(|feature| {
                feature
                    .parse::<Feature>()
                    .map_err(|_| FontError::InvalidSetting(feature.clone()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.features = parsed;
        self.previous = None;
        self.current = ShapeCache::default();
        Ok(())
    }

    /// A language is part of the word key. Mixed-language documents can
    /// revisit a language without clearing their other shaped runs.
    pub fn set_language(&mut self, language: Option<&str>) -> Result<(), FontError> {
        self.language = language
            .map(|s| s.parse().map_err(|_| FontError::InvalidSetting(s.into())))
            .transpose()?;
        Ok(())
    }

    /// Release temporary shaped words while preserving the outlines needed
    /// to emit pages. Used after body composition on a one-shot build.
    pub fn clear_words(&mut self) {
        self.current.words = HashMap::new();
        self.current.stats = ShapeStats::default();
    }

    /// Publish only after layout and serialization have succeeded.
    pub fn into_cache(self) -> ShapeCache {
        self.current
    }
}

/// Outline dependencies of a cached layout, bound to the exact ordered
/// font contents and OpenType feature settings that produced it.
pub struct GlyphSet {
    fingerprint: Option<[u8; 32]>,
    glyphs: Box<[(usize, u16)]>,
}

impl GlyphSet {
    pub fn payload_bytes(&self) -> usize {
        std::mem::size_of_val(&*self.glyphs)
    }
}

impl Fonts<'_> {
    /// Identity of the ordered font bytes and features in a cached session.
    pub fn fingerprint(&self) -> Option<[u8; 32]> {
        self.current.fingerprint
    }

    /// Track dependencies even when an earlier paragraph shaped the same word.
    pub fn capture_outlines<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> (T, GlyphSet) {
        let previous = self.captured.replace(Vec::new());
        let result = f(self);
        let mut glyphs = std::mem::replace(&mut self.captured, previous).unwrap();
        glyphs.sort_unstable();
        glyphs.dedup();
        if let Some(outer) = &mut self.captured {
            outer.extend_from_slice(&glyphs);
        }
        (
            result,
            GlyphSet {
                fingerprint: self.current.fingerprint,
                glyphs: glyphs.into_boxed_slice(),
            },
        )
    }

    /// Register current outlines for an unmodified line layout. A changed
    /// font or feature invalidates the layout before any glyph is looked up.
    pub fn restore_outlines(&mut self, set: &GlyphSet) -> bool {
        if set.fingerprint.is_none() || set.fingerprint != self.current.fingerprint {
            return false;
        }
        for &(face, id) in &set.glyphs {
            super::outline(&mut self.paths, &self.faces[face].face, face, id);
        }
        if let Some(outer) = &mut self.captured {
            outer.extend_from_slice(&set.glyphs);
        }
        true
    }
}
