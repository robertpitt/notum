//! Native equation typesetting. All dimensions are points, measured from
//! the baseline. One engine owns one font and a bounded cache of placements.
#![forbid(unsafe_code)]
mod display;
mod math;
mod model;
pub use display::{Formula, display, from_tree};
pub use model::{Expression, Kind};
pub use notum_math_expand::Definitions;
pub use notum_math_syntax::Tree;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{borrow::Cow, collections::HashMap, path::Path, sync::Arc};

/// A display can be retried at another measure without masking syntax,
/// font, or other layout errors.
#[derive(Debug)]
pub struct TooWide;

impl std::fmt::Display for TooWide {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("equation wider than column")
    }
}
impl std::error::Error for TooWide {}

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub em: f64,
    pub width: Option<f64>,
    pub inline: bool,
    /// Namespace for node and glyph identifiers when combining several displays.
    pub number: usize,
}
impl Style {
    pub fn display() -> Self {
        Self {
            em: 11.,
            width: None,
            inline: false,
            number: 1,
        }
    }
    pub fn inline() -> Self {
        Self {
            inline: true,
            ..Self::display()
        }
    }
}

#[derive(Default, Debug, Clone, Copy)]
pub struct Stats {
    pub hits: usize,
    pub misses: usize,
}
#[derive(Hash, Eq, PartialEq)]
struct Key<'a> {
    input: Cow<'a, str>,
    source_mode: Option<(usize, bool)>,
    size: u64,
    width: Option<u64>,
}

// Maximum placements and serialised bytes. Only revision passes reuse
// placements across full-document scans, so give those scans more room.
const STANDALONE_LIMITS: (usize, usize) = (512, 8 << 20);
const REVISION_LIMITS: (usize, usize) = (1024, 32 << 20);

struct Placement {
    formula: Arc<Formula>,
    bytes: usize,
    // Shared lookup lets us borrow a non-static input without copying the key.
    used: AtomicBool,
}

pub struct Engine {
    font: Cow<'static, [u8]>,
    cache: HashMap<Key<'static>, Placement>,
    revisions: bool,
    bytes: usize,
    stats: Stats,
}
impl Engine {
    pub fn new() -> Result<Self> {
        Self::with_face(notum_fonts::math_face(Path::new(""))?)
    }
    /// Keep the bundled face in read-only memory. A user-supplied face
    /// remains owned by the engine for the lifetime of its formula cache.
    pub fn with_face(font: Cow<'static, [u8]>) -> Result<Self> {
        ttf_parser::Face::parse(&font, 0)?
            .tables()
            .math
            .and_then(|m| m.constants)
            .ok_or("font lacks MATH")?;
        Ok(Self {
            font,
            cache: HashMap::new(),
            revisions: false,
            bytes: 0,
            stats: Stats::default(),
        })
    }
    pub fn font(&self) -> &[u8] {
        &self.font
    }
    /// Release cached formulas and transfer the original face to a page renderer.
    pub fn into_font(self) -> Cow<'static, [u8]> {
        self.font
    }
    pub fn stats(&self) -> Stats {
        self.stats
    }
    /// Call before each full document pass to protect unchanged placements
    /// during long sequential scans. Retain only entries used in the previous
    /// pass. A new document can reclaim their space on its next pass.
    /// The cache grows on demand up to 1,024 placements or 32 MiB of
    /// serialised payload, whichever comes first.
    pub fn begin_revision(&mut self) {
        self.revisions = true;
        self.cache.retain(|_, entry| {
            let keep = std::mem::take(entry.used.get_mut());
            if !keep {
                self.bytes -= entry.bytes;
            }
            keep
        });
    }

    pub fn typeset(&mut self, body: &str, style: Style) -> Result<Arc<Formula>> {
        if body.len() > 65536 {
            return Err("equation exceeds 64 KiB".into());
        }
        self.cached(
            body,
            Some((style.number, style.inline)),
            style.em,
            style.width,
            None,
        )
    }

    /// Recover at the next independent formula. A failed item keeps its index
    /// and never contributes a partial placement to the cache.
    pub fn typeset_many<'a>(
        &mut self,
        bodies: impl IntoIterator<Item = &'a str>,
        style: Style,
    ) -> Vec<Result<Arc<Formula>>> {
        bodies
            .into_iter()
            .enumerate()
            .map(|(i, body)| {
                let number = style.number.checked_add(i).ok_or("equation ID overflow")?;
                self.typeset(body, Style { number, ..style })
            })
            .collect()
    }
    pub fn typeset_with(
        &mut self,
        body: &str,
        style: Style,
        defs: &Definitions,
    ) -> Result<Arc<Formula>> {
        self.typeset(&defs.expand(body)?, style)
    }

    /// Place the numbered Presentation MathML produced by notum-math-syntax.
    pub fn place(&mut self, xml: &str, em: f64, width: Option<f64>) -> Result<Arc<Formula>> {
        self.cached(xml, None, em, width, None)
    }
    pub fn place_tree(&mut self, tree: &Tree, em: f64, width: Option<f64>) -> Result<Arc<Formula>> {
        self.cached(tree.mathml(), None, em, width, Some(tree))
    }
    fn cached(
        &mut self,
        input: &str,
        source_mode: Option<(usize, bool)>,
        em: f64,
        width: Option<f64>,
        tree: Option<&Tree>,
    ) -> Result<Arc<Formula>> {
        let key = Key {
            input: Cow::Borrowed(input),
            source_mode,
            size: em.to_bits(),
            width: width.map(f64::to_bits),
        };
        if let Some(placed) = self.cache.get(&key) {
            placed.used.store(true, Ordering::Relaxed);
            self.stats.hits += 1;
            return Ok(Arc::clone(&placed.formula));
        }
        self.stats.misses += 1;
        let generated = match source_mode {
            Some((number, true)) => Some(notum_math_syntax::inline_tree(
                input,
                &number.to_string(),
                false,
            )?),
            Some((number, false)) => Some(notum_math_syntax::display_tree(input, number)?),
            None => None,
        };
        let formula = Arc::new(match tree.or(generated.as_ref()) {
            Some(t) => display::from_tree(&self.font, t, em, width)?,
            None => display::fit(&self.font, input, em, width)?,
        });
        // Limit retained serialised payload as well as the number of drawings.
        let bytes = input.len() + formula.mathml().len() + formula.svg.len() + formula.text.len();
        let (max_placements, max_payload) = if self.revisions {
            REVISION_LIMITS
        } else {
            STANDALONE_LIMITS
        };
        if bytes <= max_payload {
            if self.cache.len() >= max_placements || bytes + self.bytes > max_payload {
                // Flushing here makes a document over budget miss on every
                // display, even if only one equation changed.
                if self.revisions {
                    return Ok(formula);
                }
                self.cache.clear();
                self.bytes = 0;
            }
            self.bytes += bytes;
            // Copy the input only when a complete placement will be retained.
            let stored = Key {
                input: Cow::Owned(input.to_owned()),
                ..key
            };
            self.cache.insert(
                stored,
                Placement {
                    formula: Arc::clone(&formula),
                    bytes,
                    used: AtomicBool::new(true),
                },
            );
        }
        Ok(formula)
    }
}
