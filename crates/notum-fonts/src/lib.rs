//! Shape words against caller-provided font bytes and collect reusable SVG outlines.
#![forbid(unsafe_code)]

mod cache;
mod outline;
mod runs;
pub use cache::{GlyphSet, ShapeCache, ShapeStats};
use cache::{Style, Word};
pub use outline::Outline;
pub use runs::{Glyph, ParagraphOrder, ShapedRun};

use harfrust::{Feature, FontRef, Language, ShapePlan, Shaper, ShaperData};
use std::{
    collections::BTreeMap,
    fmt::{self, Write},
    sync::{Arc, OnceLock},
};
use ttf_parser::{Face, GlyphId};

/// Font loading and word shaping failures.
#[derive(Debug)]
#[non_exhaustive]
pub enum FontError {
    InvalidFont { index: usize, reason: String },
    InvalidIndex(usize),
    InvalidSize,
    InvalidSetting(String),
    MissingGlyph(String),
}

impl fmt::Display for FontError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFont { index, reason } => write!(f, "invalid font {index}: {reason}"),
            Self::InvalidIndex(index) => write!(f, "unknown font index {index}"),
            Self::InvalidSetting(s) => write!(f, "invalid shape setting {s}"),
            Self::InvalidSize => f.write_str("font size must be positive and finite"),
            Self::MissingGlyph(text) => write!(f, "missing glyph in {text}"),
        }
    }
}

impl std::error::Error for FontError {}

struct Prepared<'a> {
    bytes: &'a [u8],
    font: FontRef<'a>,
    data: ShaperData,
}

/// Reusable shaping data. The caller retains ownership of the original font bytes.
pub struct FontSet<'a> {
    fonts: Vec<Prepared<'a>>,
}

impl<'a> FontSet<'a> {
    /// Prepare one text face per byte buffer, preserving caller order.
    /// Returns the offending index if a font cannot be read by the shaper.
    pub fn new(data: &'a [Vec<u8>]) -> Result<Self, FontError> {
        Self::from_bytes(data)
    }

    /// Prepare borrowed or owned font buffers without copying their data.
    pub fn from_bytes(data: &'a [impl AsRef<[u8]>]) -> Result<Self, FontError> {
        let mut fonts = Vec::with_capacity(data.len());
        for (index, bytes) in data.iter().enumerate() {
            let bytes = bytes.as_ref();
            let font = FontRef::new(bytes).map_err(|e| FontError::InvalidFont {
                index,
                reason: e.to_string(),
            })?;
            fonts.push(Prepared {
                bytes,
                data: ShaperData::new(&font),
                font,
            });
        }
        Ok(Self { fonts })
    }

    /// Start a fresh document with empty glyph and word caches.
    /// Reports any font that the outline parser cannot read.
    pub fn session(&self) -> Result<Fonts<'_>, FontError> {
        let mut faces = Vec::with_capacity(self.fonts.len());
        for (index, prepared) in self.fonts.iter().enumerate() {
            let face = Face::parse(prepared.bytes, 0).map_err(|e| FontError::InvalidFont {
                index,
                reason: e.to_string(),
            })?;
            faces.push(Font {
                face,
                shaper: prepared.data.shaper(&prepared.font).build(),
                plans: Default::default(),
            });
        }
        Ok(Fonts {
            faces,
            paths: BTreeMap::new(),
            current: ShapeCache::default(),
            previous: None,
            captured: None,
            printing: false,
            language: None,
            features: Vec::new(),
        })
    }
}

struct Font<'a> {
    face: Face<'a>,
    shaper: Shaper<'a>,
    // Usually one plan for letters and one for numbers or punctuation.
    plans: [OnceLock<Box<ShapePlan>>; 2],
}

/// Per-document word cache and glyph outlines.
pub struct Fonts<'a> {
    printing: bool,
    faces: Vec<Font<'a>>,
    paths: BTreeMap<(usize, u16), String>,
    current: ShapeCache,
    previous: Option<&'a ShapeCache>,
    captured: Option<Vec<(usize, u16)>>,
    language: Option<Language>,
    features: Vec<Feature>,
}

use notum_page::{Drawing, Glyph as PageGlyph, Paint, fixed};

impl Fonts<'_> {
    /// Use only on a fresh, uncached print session. Ordinary editor caches
    /// never retain this extra display list.
    pub fn record_drawing(&mut self) {
        self.printing = true;
    }
    pub fn printing(&self) -> bool {
        self.printing
    }

    /// Outlines keyed by face index and glyph ID, in deterministic order.
    /// A space can have a positive advance and an empty outline.
    #[must_use]
    pub fn paths(&self) -> &BTreeMap<(usize, u16), String> {
        &self.paths
    }

    /// Return the horizontal advance in points and the positioned SVG glyph
    /// references for one word. Returns an error for an unknown face, missing
    /// glyph or nonpositive or nonfinite size.
    pub fn word(&mut self, font: usize, text: &str, sz: f64) -> Result<(f64, String), FontError> {
        self.with_word(font, text, sz, |word| (word.width, word.svg.to_string()))
    }

    /// Measure with the same shaper and cache without copying SVG or print data.
    pub fn word_width(&mut self, font: usize, text: &str, sz: f64) -> Result<f64, FontError> {
        self.with_word(font, text, sz, |word| word.width)
    }

    /// Repeated words share one immutable, positioned SVG fragment. Typed
    /// drawing commands can still be moved into the destination line.
    pub fn shared_word(
        &mut self,
        font: usize,
        text: &str,
        sz: f64,
    ) -> Result<(f64, Arc<str>, Drawing), FontError> {
        self.with_word(font, text, sz, |word| {
            (word.width, Arc::clone(&word.svg), word.ink.clone())
        })
    }

    /// The returned drawing shares the SVG's rounded scale and shaping run.
    pub fn draw_word(
        &mut self,
        font: usize,
        text: &str,
        sz: f64,
    ) -> Result<(f64, String, Drawing), FontError> {
        self.with_word(font, text, sz, |word| {
            (word.width, word.svg.to_string(), word.ink.clone())
        })
    }

    // Read through the cache without cloning its Arc for each occurrence.
    fn with_word<T>(
        &mut self,
        font: usize,
        text: &str,
        sz: f64,
        read: impl FnOnce(&Word) -> T,
    ) -> Result<T, FontError> {
        if font >= self.faces.len() {
            return Err(FontError::InvalidIndex(font));
        }
        if !sz.is_finite() || sz <= 0. {
            return Err(FontError::InvalidSize);
        }
        let style = Style {
            printing: self.printing,
            face: font,
            size: sz.to_bits(),
            language: self.language.clone(),
        };
        if let Some(word) = self.current.get(&style, text) {
            if let Some(glyphs) = &mut self.captured {
                glyphs.extend_from_slice(&word.glyphs);
            }
            return Ok(read(word));
        }
        let prior = self.previous.and_then(|old| old.get(&style, text)).cloned();
        let reused = prior.is_some();
        let word = match prior {
            Some(word) => {
                for &(face, id) in &word.glyphs {
                    outline(&mut self.paths, &self.faces[face].face, face, id);
                }
                word
            }
            None => Arc::new(self.shape_word(font, text, sz)?),
        };
        if let Some(glyphs) = &mut self.captured {
            glyphs.extend_from_slice(&word.glyphs);
        }
        let result = read(&word);
        self.current.record(style, text, word, reused);
        Ok(result)
    }

    fn shape_word(&mut self, font: usize, text: &str, sz: f64) -> Result<Word, FontError> {
        let mut glyphs = Vec::new();
        let mut ink = Drawing::default();
        let mut svg = String::new();
        if self.faces.len() > 3 && !text.is_ascii() {
            let run = self.shape_run(font, text, 0, sz, self.language.as_ref(), &self.features)?;
            glyphs.reserve_exact(run.glyphs.len());
            let rtl = text.chars().any(rtl_character);
            let mut last_cluster = None;
            for g in run.glyphs {
                let f = &self.faces[g.face];
                glyphs.push((g.face, g.id));
                if outline(&mut self.paths, &f.face, g.face, g.id) {
                    let scale = sz / f64::from(f.face.units_per_em());
                    // Contextual forms can share a glyph ID and one base
                    // character may be drawn as a skeleton plus separate dots.
                    // A cluster contributes its source exactly once.
                    if self.printing {
                        let cluster = rtl.then(|| {
                            if last_cluster == Some(g.source.start) {
                                String::new()
                            } else {
                                text[g.source.clone()].to_owned()
                            }
                        });
                        ink.0.push(Paint::Glyphs {
                            face: Some(g.face),
                            scale: notum_page::precision::<6>(scale),
                            glyphs: Box::new([PageGlyph {
                                id: g.id,
                                x: g.x / scale,
                                baseline: g.y / scale,
                            }]),
                            cluster,
                        });
                    }
                    svg.push_str("<g");
                    if rtl {
                        svg.push_str(r#" data-cluster=""#);
                        if last_cluster != Some(g.source.start) {
                            for c in text[g.source.clone()].chars() {
                                write!(svg, "&#x{:x};", c as u32).unwrap();
                            }
                        }
                        last_cluster = Some(g.source.start);
                        svg.push('"');
                    }
                    let factor = fixed::<6>(scale);
                    let _ = write!(
                        svg,
                        r##" transform="scale({factor} -{factor})"><use href="#f{}-{}" x="{}" y="{}"/></g>"##,
                        g.face,
                        g.id,
                        g.x / scale,
                        g.y / scale
                    );
                }
            }
            return Ok(Word {
                ink,
                width: run.width,
                svg: svg.into(),
                glyphs: glyphs.into_boxed_slice(),
            });
        }
        let f = &self.faces[font];
        let scale = sz / f64::from(f.face.units_per_em());
        let shaped = f.shape(text, None, self.language.as_ref(), &self.features);
        let count = shaped.glyph_infos().len();
        glyphs.reserve_exact(count);
        svg.reserve_exact(52 + 40 * count);
        let factor = fixed::<6>(scale);
        let _ = write!(svg, r#"<g transform="scale({factor} -{factor})">"#);
        let mut x = 0_i64;
        let mut positioned = Vec::new();
        if self.printing {
            positioned.reserve_exact(count);
        }
        for (g, p) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
            let id = g.glyph_id as u16;
            if id == 0 {
                return Err(FontError::MissingGlyph(text.into()));
            }
            glyphs.push((font, id));
            if outline(&mut self.paths, &f.face, font, id) {
                if self.printing {
                    positioned.push(PageGlyph {
                        id,
                        x: (x + i64::from(p.x_offset)) as f64,
                        baseline: f64::from(p.y_offset),
                    });
                }
                write!(
                    svg,
                    r##"<use href="#f{font}-{id}" x="{}" y="{}"/>"##,
                    x + i64::from(p.x_offset),
                    p.y_offset
                )
                .unwrap();
            }
            x += i64::from(p.x_advance);
        }
        svg.push_str("</g>");
        if !positioned.is_empty() {
            ink.0.push(Paint::Glyphs {
                face: Some(font),
                scale: notum_page::precision::<6>(scale),
                glyphs: positioned.into_boxed_slice(),
                cluster: None,
            });
        }
        Ok(Word {
            ink,
            width: x as f64 * scale,
            svg: svg.into(),
            glyphs: glyphs.into_boxed_slice(),
        })
    }
}

fn outline(
    paths: &mut BTreeMap<(usize, u16), String>,
    face: &Face<'_>,
    index: usize,
    id: u16,
) -> bool {
    let path = paths.entry((index, id)).or_insert_with(|| {
        let mut path = Outline::default();
        face.outline_glyph(GlyphId(id), &mut path);
        path.0
    });
    !path.is_empty()
}

mod files;
pub use files::{
    FALLBACK_NAMES, MONO_NAME, NAMES, bundle_fingerprint, bundled_fallbacks, fallback_paths,
    family_faces, family_math, load, math, math_face, regular_face, shared_fallback_dir,
    text_faces, with_fallbacks,
};

/// Visual token order for a line. Callers retain the original logical order
/// for accessibility and extraction. Each index refers to one input token.
#[must_use]
pub fn visual_order(words: &[&str]) -> Vec<usize> {
    ParagraphOrder::new(words.iter().copied()).line(0, words.len())
}

/// Strong right-to-left text may use contextual forms without Unicode cmap entries.
#[must_use]
pub fn rtl_character(c: char) -> bool {
    use unicode_bidi::BidiClass::{AL, R};
    !c.is_ascii() && matches!(unicode_bidi::bidi_class(c), AL | R)
}
