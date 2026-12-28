//! Lay out Notum's Presentation MathML subset using OpenType MATH metrics.
//!
//! All outputs share placement. Glyph outlines are interned once per
//! expression, with positions for the SVG and vector drawing retained.
//! Indexed roots use the degree metrics of the active math font. Construction
//! assemblies use up to 127 repeats of each extender and 64 distinct parts.
//! Only one prescript pair is supported. Style overrides accept absolute
//! script levels 0–2. A font without a requested math alphabet, delimiter
//! or glyph produces a diagnostic instead of silently omitting the symbol.
//! This renderer expects parser-generated MathML with stable node IDs.
use super::Result;
use notum_fonts::Outline;
use notum_math_syntax::Element;
use notum_page::{Bounds, Drawing, Glyph, Paint, fixed};
use std::{
    collections::{BTreeMap, HashSet, btree_map::Entry},
    fmt::Write,
};
use ttf_parser::{
    Face, GlyphId, Rect,
    math::{Constants, GlyphAssembly},
};
type Elem<'a> = &'a Element;

// All dimensions are points. Placement is relative to the baseline, y down.
#[derive(Default)]
pub(crate) struct Frame {
    pub w: f64,
    pub up: f64,
    pub down: f64,
    pub svg: String,
    pub ink: Drawing,
}
impl Frame {
    // Neither bundled MATH face includes U+03DD. An original outline keeps
    // the descending stem and hooked middle arm, in 1000 design units. Both
    // painting paths share this shape and the original ϝ stays in MathML.
    fn digamma(em: f64, color: Option<&str>) -> Self {
        // A PDF vector is painted as its own SVG document. Copy the inherited
        // colour into the path so it also survives outside its SVG parent.
        let fill = color.map(|c| format!(r#" fill="{c}""#)).unwrap_or_default();
        let vector = format!(
            concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="500" height="640">"#,
                r#"<path{} d="M145 5H475L455 108H431Q437 44 379 44H212L179 220H390L354 396H327Q340 261 294 261H171L103 617Q99 637 69 637Q31 637 37 608Z"/>"#,
                "</svg>"
            ),
            fill
        );
        let scale = em / 1000.;
        let up = 440. * scale;
        let svg = format!(
            r#"<g data-role="vector" transform="translate(0 -{up}) scale({scale})">{vector}</g>"#
        );
        let mut ink = Drawing::default();
        ink.put(
            0.,
            -up,
            Drawing::one(Paint::Vector {
                source: vector,
                scale,
            }),
        );
        Self {
            w: 500. * scale,
            up,
            down: 200. * scale,
            ink,
            svg,
        }
    }
    fn put(&mut self, b: Frame, x: f64, y: f64) {
        self.ink.put(
            notum_page::precision::<5>(x),
            notum_page::precision::<5>(y),
            b.ink,
        );
        self.w = self.w.max(x + b.w);
        self.up = self.up.max(b.up - y);
        self.down = self.down.max(b.down + y);
        self.svg.reserve(b.svg.len() + 56);
        let _ = write!(
            self.svg,
            r#"<g transform="translate({} {})">"#,
            fixed::<5>(x),
            fixed::<5>(y),
        );
        self.svg.push_str(&b.svg);
        self.svg.push_str("</g>");
    }
    fn rule(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.put(
            Frame {
                w,
                down: h,
                ink: Drawing::one(Paint::Rect(Bounds {
                    x: 0.,
                    y: 0.,
                    width: notum_page::precision::<5>(w),
                    height: notum_page::precision::<5>(h),
                })),
                svg: format!(
                    r#"<rect width="{}" height="{}"/>"#,
                    fixed::<5>(w),
                    fixed::<5>(h)
                ),
                ..Self::default()
            },
            x,
            y,
        )
    }
    fn center(&mut self, b: Frame, y: f64) {
        let x = (self.w - b.w) / 2.;
        self.put(b, x, y)
    }
    fn mark(mut self, n: Elem) -> Self {
        let id = n.attribute("id").unwrap();
        if let Some(color) = n.attribute("mathcolor") {
            self.svg = format!(r#"<g fill="{color}">{}</g>"#, self.svg);
            self.ink = self.ink.fill(color.to_owned());
        }
        let mut svg = String::with_capacity(self.svg.len() + id.len() + 80);
        let _ = write!(
            svg,
            r#"<g data-node="{id}" data-box="0 {} {} {}">"#,
            fixed::<4>(-self.up),
            fixed::<4>(self.w),
            fixed::<4>(self.up + self.down),
        );
        svg.push_str(&self.svg);
        svg.push_str("</g>");
        self.svg = svg;
        self
    }
}
pub(crate) fn children(n: Elem) -> Vec<Elem> {
    n.children.iter().collect()
}
fn italic(c: char) -> char {
    match c {
        'h' => 'ℎ',
        // Greek small letters, including final sigma, occupy parallel ranges.
        'α'..='ω' => char::from_u32(0x1d6fc + c as u32 - 'α' as u32).unwrap(),
        'ϵ' => '𝜖',
        'ϑ' => '𝜗',
        'ϰ' => '𝜘',
        'ϕ' => '𝜙',
        'ϱ' => '𝜚',
        'ϖ' => '𝜛',
        'a'..='z' => char::from_u32(0x1d44e + c as u32 - 'a' as u32).unwrap(),
        'A'..='Z' => char::from_u32(0x1d434 + c as u32 - 'A' as u32).unwrap(),
        _ => c,
    }
}
// Mathematical alphanumeric ranges have holes for letters already encoded
// in Unicode's Letterlike Symbols block. Keep the source letter in MathML.
fn styled(ch: char, variant: &str) -> Result<char> {
    const SCRIPT: &str = "𝒜ℬ𝒞𝒟ℰℱ𝒢ℋℐ𝒥𝒦ℒℳ𝒩𝒪𝒫𝒬ℛ𝒮𝒯𝒰𝒱𝒲𝒳𝒴𝒵";
    const DOUBLE: &str = "𝔸𝔹ℂ𝔻𝔼𝔽𝔾ℍ𝕀𝕁𝕂𝕃𝕄ℕ𝕆ℙℚℝ𝕊𝕋𝕌𝕍𝕎𝕏𝕐ℤ";
    const FRAKTUR: &str = "𝔄𝔅ℭ𝔇𝔈𝔉𝔊ℌℑ𝔍𝔎𝔏𝔐𝔑𝔒𝔓𝔔ℜ𝔖𝔗𝔘𝔙𝔚𝔛𝔜ℨ";
    let index = match ch {
        'A'..='Z' => Some((ch as u8 - b'A') as usize),
        'a'..='z' => Some((ch as u8 - b'a') as usize + 26),
        _ => None,
    };
    let letter = if variant == "normal" {
        Some(ch)
    } else if variant == "italic" {
        Some(italic(ch))
    } else if let Some(i) = index {
        match variant {
            "script" if i < 26 => SCRIPT.chars().nth(i),
            "bold-script" => char::from_u32(0x1d4d0 + i as u32),
            "script" => "𝒶𝒷𝒸𝒹ℯ𝒻ℊ𝒽𝒾𝒿𝓀𝓁𝓂𝓃ℴ𝓅𝓆𝓇𝓈𝓉𝓊𝓋𝓌𝓍𝓎𝓏".chars().nth(i - 26),
            "double-struck" if i < 26 => DOUBLE.chars().nth(i),
            "fraktur" if i < 26 => FRAKTUR.chars().nth(i),
            "bold" => char::from_u32(0x1d400 + i as u32),
            "bold-italic" => char::from_u32(0x1d468 + i as u32),
            "sans-serif" => char::from_u32(0x1d5a0 + i as u32),
            "monospace" => char::from_u32(0x1d670 + i as u32),
            "double-struck" => char::from_u32(0x1d538 + i as u32),
            "fraktur" => char::from_u32(0x1d504 + i as u32),
            _ => None,
        }
    } else if let Some(i) = ch.to_digit(10) {
        match variant {
            "bold" | "bold-italic" => char::from_u32(0x1d7ce + i),
            "double-struck" => char::from_u32(0x1d7d8 + i),
            "sans-serif" => char::from_u32(0x1d7e2 + i),
            "monospace" => char::from_u32(0x1d7f6 + i),
            _ => None,
        }
    } else if matches!(variant, "bold" | "bold-italic") {
        let greek = "ΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡϴΣΤΥΦΧΨΩ∇αβγδεζηθικλμνξοπρςστυφχψω∂ϵϑϰϕϱϖ";
        let base = if variant == "bold" { 0x1d6a8 } else { 0x1d71c };
        greek
            .chars()
            .position(|c| c == ch)
            .and_then(|i| char::from_u32(base + i as u32))
    } else {
        None
    };
    letter.ok_or_else(|| format!("unavailable {variant} mathematical character {ch}").into())
}

// Classify the base of an embellished operator before deciding whether a
// binary symbol is unary. Explicit spaces keep their own advances.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Atom {
    Ordinary,
    Prefix,
    Binary,
    Relation,
    Open,
    Delimited,
    Close,
    Punct,
    Space,
}
fn base(mut node: Elem) -> Elem {
    while matches!(
        node.kind.name(),
        "msup" | "msub" | "msubsup" | "mover" | "munder" | "munderover" | "mmultiscripts"
    ) {
        let Some(base) = node.first_element_child() else {
            break;
        };
        node = base;
    }
    node
}
fn classify(node: Elem) -> Atom {
    use Atom::*;
    let node = base(node);
    if node.has_tag_name("mspace") {
        return Space;
    }
    match node.attribute("data-tex-class") {
        Some("rel") => return Relation,
        Some("bin") => return Binary,
        Some("ord") => return Ordinary,
        _ => {}
    }
    if node.has_tag_name("mrow")
        && node
            .first_element_child()
            .is_some_and(|n| n.attribute("fence") == Some("true"))
    {
        return Delimited;
    }
    if !node.has_tag_name("mo") {
        return Ordinary;
    }
    if node.attribute("form") == Some("prefix") {
        return Prefix;
    }
    match node.text().unwrap_or("") {
        "(" | "[" | "{" | "⟨" | "⌊" | "⌈" => Open,
        ")" | "]" | "}" | "⟩" | "⌋" | "⌉" => Close,
        "," | ";" => Punct,
        "=" | "→" | "≤" | "≥" | "<" | ">" | "≠" | "≪" | "≫" | "≈" | "≡" | "∼" | "≃" | "≅" | "∝"
        | "⊥" | "∥" | "∣" | "∈" | "∉" | "⊂" | "⊃" | "⊆" | "⊇" | "←" | "↔" | "↦" | "⇒" | "⇐"
        | "⇔" | "⊑" | "⊒" | "⊊" | "⊋" | "⟶" | "⟵" | "⟷" | "⟹" | "⟸" | "⟺" | "⟼" | "↪" | "↩"
        | "⇌" | "⇝" | "≜" | "≔" | "≕" | "≐" | "⩽" | "⩾" | "≲" | "≳" | "≺" | "≻" | "⪯" | "⪰"
        | "≍" | "∋" | "⊢" | "⊨" | "⊣" | "⋈" | "∤" | "∦" | "≰" | "≱" | "≁" | "⊈" | "⊉" => {
            Relation
        }
        "+" | "−" | "×" | "⋅" | "±" | "∓" | "÷" | "∘" | "⊕" | "⊗" | "∩" | "∪" | "∧" | "∨" | "∗"
        | "⋆" | "•" | "∖" | "⨿" | "⊎" | "⊔" | "⊓" | "⊙" | "⊘" | "⊖" | "○" | "≀" | "⊞" | "⊟"
        | "⊠" => Binary,
        _ => Ordinary,
    }
}
fn spacing(args: &[Elem], level: u8, em: f64) -> Vec<f64> {
    use Atom::*;
    let mut classes: Vec<_> = args.iter().copied().map(classify).collect();
    let mut pads = vec![0.; args.len()];
    let mut previous = None;
    for i in 0..args.len() {
        if classes[i] == Space {
            continue;
        }
        let next = classes[i + 1..].iter().find(|a| **a != Space).copied();
        if classes[i] == Binary
            && (matches!(
                previous,
                None | Some(Binary | Open | Relation | Punct | Prefix)
            ) || matches!(next, None | Some(Relation | Close | Punct)))
        {
            classes[i] = Ordinary;
        }
        let mu = match (previous, classes[i]) {
            _ if level >= 2 => 0.,
            (Some(Relation), Relation) => 0.,
            (_, Relation) | (Some(Relation), _) => 5.,
            (_, Binary) | (Some(Binary), _) => 4.,
            (Some(Prefix), Ordinary | Prefix) if i > 0 && classes[i - 1] != Space => 3.,
            (Some(Punct), _) => 3.,
            _ => 0.,
        };
        pads[i] = em * mu / 18.;
        previous = Some(classes[i]);
    }
    pads
}

fn length(input: &str, em: f64, face: &Face<'_>) -> Result<f64> {
    let (number, unit) = if let Some(value) = input.strip_suffix("em") {
        (value, em)
    } else if let Some(value) = input.strip_suffix("ex") {
        let height = face
            .x_height()
            .filter(|&x| x > 0)
            .ok_or("font lacks x-height")?;
        (
            value,
            em * f64::from(height) / f64::from(face.units_per_em()),
        )
    } else if let Some(value) = input.strip_suffix("pt") {
        (value, 1.)
    } else {
        return Err("expected em, ex or pt math dimension".into());
    };
    let value = number.parse::<f64>()?;
    if !value.is_finite() || value.abs() > 4096. {
        return Err("invalid math dimension".into());
    }
    Ok(value * unit)
}

/// Geometry in font units, shared by all sizes of one glyph in a formula.
pub(super) struct GlyphDefinition {
    pub path: String,
    bounds: Rect,
    advance: u16,
}

struct Engine<'a> {
    inherited: Option<String>,
    vector_colors: BTreeMap<&'a str, &'a str>,
    face: Face<'a>,
    c: Constants<'a>,
    defs: BTreeMap<u16, GlyphDefinition>,
    em: f64,
}
impl Engine<'_> {
    fn size(&self, level: u8) -> f64 {
        self.em
            * f64::from(match level {
                0 | 1 => 100,
                2 => self.c.script_percent_scale_down(),
                _ => self.c.script_script_percent_scale_down(),
            })
            / 100.
    }
    fn glyph(&mut self, g: GlyphId, s: f64) -> Result<Frame> {
        self.glyph_with_bounds(g, s, "missing glyph box")
            .map(|(frame, _)| frame)
    }

    fn glyph_with_bounds(
        &mut self,
        g: GlyphId,
        s: f64,
        missing: &'static str,
    ) -> Result<(Frame, Rect)> {
        // ttf-parser calculates bounds while walking the outline. A separate
        // bounding-box query would traverse the same curves a second time.
        let definition = match self.defs.entry(g.0) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let mut out = Outline::default();
                let bounds = self.face.outline_glyph(g, &mut out).ok_or(missing)?;
                let advance = self
                    .face
                    .glyph_hor_advance(g)
                    .ok_or("missing glyph advance")?;
                entry.insert(GlyphDefinition {
                    path: out.0,
                    bounds,
                    advance,
                })
            }
        };
        let bounds = definition.bounds;
        let frame = Frame {
            w: f64::from(definition.advance) * s,
            up: f64::from(bounds.y_max) * s,
            down: -f64::from(bounds.y_min) * s,
            ink: Drawing::one(Paint::Glyphs {
                face: None,
                scale: s,
                glyphs: Box::new([Glyph {
                    id: g.0,
                    x: 0.,
                    baseline: 0.,
                }]),
                cluster: None,
            }),
            svg: format!(r##"<use href="#g{}" transform="scale({s} -{s})"/>"##, g.0),
        };
        Ok((frame, bounds))
    }
    // MATH assembly parts run bottom to top. Use equal repeats for both halves
    // of a brace and distribute the overlap across all joins.
    fn stretch(&mut self, ch: char, h: f64, s: f64) -> Result<Frame> {
        let g = self.face.glyph_index(ch).ok_or("missing delimiter")?;
        let variants = self
            .face
            .tables()
            .math
            .unwrap()
            .variants
            .ok_or("missing variants")?;
        let v = variants
            .vertical_constructions
            .get(g)
            .ok_or("no vertical construction")?;
        let mut largest = None;
        for candidate in v.variants {
            largest = Some(candidate.variant_glyph);
            if f64::from(candidate.advance_measurement) * s + 0.001 >= h {
                return self.glyph(candidate.variant_glyph, s);
            }
        }
        // Some MATH tables (including Pagella's integrals) have a finite
        // ladder of display operators ending just below the preferred height.
        let Some(a) = v.assembly else {
            return self.glyph(largest.unwrap_or(g), s);
        };
        self.assemble(a, variants.min_connector_overlap, h, s, false)
    }
    fn assemble(
        &mut self,
        a: GlyphAssembly<'_>,
        overlap_min: u16,
        length_pt: f64,
        s: f64,
        horizontal: bool,
    ) -> Result<Frame> {
        let min = f64::from(overlap_min);
        let target = length_pt / s;
        if a.parts.len() > 64 {
            return Err("too many MATH assembly parts".into());
        }
        for reps in 0..128 {
            let parts: Vec<_> = a
                .parts
                .into_iter()
                .flat_map(|p| {
                    std::iter::repeat_n(p, if p.part_flags.extender() { reps } else { 1 })
                })
                .collect();
            if parts.len() < 2 {
                continue;
            }
            let joins = (parts.len() - 1) as f64;
            let length: f64 = parts.iter().map(|p| f64::from(p.full_advance)).sum();
            if length - min * joins < target {
                continue;
            }
            let max = parts
                .windows(2)
                .map(|p| p[0].end_connector_length.min(p[1].start_connector_length))
                .min()
                .unwrap();
            let overlap = ((length - target) / joins).min(f64::from(max));
            let mut result = Frame::default();
            if overlap < min {
                return Err("insufficient MATH connector".into());
            }
            let mut pen = 0.;
            for p in parts {
                let (x, y) = if horizontal { (pen, 0.) } else { (0., -pen) };
                result.put(self.glyph(p.glyph_id, s)?, x, y);
                pen += (f64::from(p.full_advance) - overlap) * s;
            }
            if horizontal {
                result.w = pen + overlap * s;
            }
            result.svg = format!(r#"<g data-assembly="{reps}">{}</g>"#, result.svg);
            return Ok(result);
        }
        Err("construction exceeds assembly limit".into())
    }
    // Normalise combining marks by their ink bounds. The base stays on its
    // original baseline regardless of whether the accent has zero advance.
    fn accent(&mut self, node: Elem, width: f64, s: f64) -> Result<Frame> {
        let mut mark = Frame::default();
        let ch = node
            .text()
            .and_then(|v| v.chars().next())
            .ok_or("missing mathematical accent")?;
        if ch == '‾' {
            mark.rule(
                0.,
                0.,
                width,
                f64::from(self.c.overbar_rule_thickness().value) * s,
            );
        } else {
            let wide = node.attribute("stretchy") == Some("true");
            let ch = match (ch, wide) {
                ('ˆ', true) => '̂',
                ('˜', true) => '̃',
                _ => ch,
            };
            let mut g = self
                .face
                .glyph_index(ch)
                .ok_or("missing mathematical accent glyph")?;
            if wide
                && let Some(v) = self.face.tables().math.and_then(|m| m.variants)
                && let Some(construct) = v.horizontal_constructions.get(g)
            {
                let mut advance = 0.;
                for variant in construct.variants {
                    g = variant.variant_glyph;
                    advance = f64::from(variant.advance_measurement) * s;
                    if advance >= width {
                        break;
                    }
                }
                if advance < width
                    && let Some(a) = construct.assembly
                {
                    let assembled = self.assemble(a, v.min_connector_overlap, width, s, true)?;
                    let y = assembled.up;
                    mark.put(assembled, 0., y);
                    return Ok(mark.mark(node));
                }
            }
            let (glyph, bounds) = self.glyph_with_bounds(g, s, "missing accent bounds")?;
            mark.put(
                glyph,
                -f64::from(bounds.x_min) * s,
                f64::from(bounds.y_max) * s,
            );
            mark.w = f64::from(bounds.width()) * s;
        }
        Ok(mark.mark(node))
    }

    fn layout(&mut self, n: Elem, level: u8) -> Result<Frame> {
        if n.has_tag_name("mstyle")
            && let Some(size) = n.attribute("mathsize")
        {
            let prior = self.em;
            self.em *= match size {
                "100%" => 1.,
                "90%" => 0.9,
                "70%" => 0.7,
                "50%" => 0.5,
                _ => return Err("unsupported math size".into()),
            };
            let out = self.place_node(n, level);
            self.em = prior;
            return out;
        }
        if n.has_tag_name("mstyle")
            && let Some(variant) = n.attribute("mathvariant")
        {
            let prior = self.inherited.replace(variant.to_string());
            let out = self.place_node(n, level);
            self.inherited = prior;
            return out;
        }
        self.place_node(n, level)
    }
    fn place_node(&mut self, n: Elem, level: u8) -> Result<Frame> {
        use super::Kind;
        let tag = n.kind;
        // Display and text share the font size but have different fraction,
        // radical and operator placement. Script sizes saturate at level 3.
        let level = match n.attribute("scriptlevel") {
            Some("0") => 1,
            Some("1") => 2,
            Some("2") => 3,
            Some(_) => return Err("unsupported script level".into()),
            None => level.min(3),
        };
        let level = match n.attribute("displaystyle") {
            Some("true") => 0,
            Some("false") => level.max(1),
            _ => level,
        };
        let em = self.size(level);
        let s = em / f64::from(self.face.units_per_em());
        let c = self.c;
        let pt = |v: i16| f64::from(v) * s;
        let axis = pt(c.axis_height().value);
        let script = level.max(1) + 1;
        let display = level == 0;
        let args = children(n);
        let arity = match tag {
            Kind::Identifier | Kind::Operator | Kind::Number | Kind::Text | Kind::Space => Some(0),
            Kind::SquareRoot | Kind::Cell | Kind::Enclosure | Kind::Padded => Some(1),
            Kind::Fraction
            | Kind::Root
            | Kind::Subscript
            | Kind::Superscript
            | Kind::Under
            | Kind::Over => Some(2),
            Kind::SubSup | Kind::UnderOver => Some(3),
            Kind::MultiScripts => Some(4),
            _ => None,
        };
        if arity.is_some_and(|a| a != args.len()) {
            return Err(format!("wrong arity for {tag:?}").into());
        }
        if tag == Kind::Operator
            && matches!(n.text(), Some("←" | "→"))
            && let Some(width) = n.attribute("data-arrow-width")
        {
            let arrow = self.accent(n, length(width, em, &self.face)?, s)?;
            let dy = -axis - arrow.down / 2.;
            let mut aligned = Frame::default();
            aligned.put(arrow, 0., dy);
            return Ok(aligned);
        }
        let mut out = Frame::default();
        match tag {
            Kind::Identifier | Kind::Number | Kind::Operator | Kind::Text => {
                let value = n.text().ok_or("empty token")?;
                let inherited = self.inherited.clone();
                let variant = n.attribute("mathvariant").or(inherited.as_deref());
                let variable = tag == Kind::Identifier
                    && value.chars().count() == 1
                    && n.attribute("mathvariant") != Some("normal");
                let correction = n.attribute("data-italic-correction") == Some("true");
                for (index, mut ch) in value.char_indices() {
                    let last = index + ch.len_utf8() == value.len();
                    if ch == '\u{2009}' && tag == Kind::Operator {
                        out.w += em / 6.;
                        continue;
                    }
                    if ch.is_whitespace() {
                        // A space advances the pen but has no drawable outline.
                        let advance = self
                            .face
                            .glyph_index(' ')
                            .and_then(|g| self.face.glyph_hor_advance(g))
                            .ok_or("missing space in mathematics font")?;
                        out.w += f64::from(advance) * s;
                        continue;
                    }
                    let small_cap =
                        n.attribute("data-small-caps") == Some("true") && ch.is_ascii_lowercase();
                    if small_cap {
                        ch = ch.to_ascii_uppercase();
                    }
                    if let Some(variant) = variant {
                        // Punctuation and operators have no Unicode alphabet variant.
                        if ch.is_alphanumeric() || matches!(ch, '∇' | '∂') {
                            ch = styled(ch, variant)?;
                        }
                    } else if variable {
                        ch = italic(ch);
                    }
                    let glyph = if let Some(size) = n.attribute("minsize") {
                        let target = size.trim_end_matches("em").parse::<f64>()? * em;
                        let glyph = self.stretch(ch, target, s)?;
                        let offset = (glyph.up - glyph.down) / 2. - axis;
                        let mut fixed = Frame::default();
                        fixed.put(glyph, 0., offset);
                        fixed
                    } else if display
                        && tag == Kind::Operator
                        && matches!(ch, '∑' | '∏' | '∐' | '∫'..='∳' | '⋀'..='⋃' | '⨀'..='⨆')
                    {
                        self.stretch(ch, f64::from(c.display_operator_min_height()) * s, s)?
                    } else if let Some(id) = self.face.glyph_index(ch) {
                        self.glyph(id, if small_cap { s * 0.8 } else { s })?
                    } else if ch == 'ϝ' {
                        let color = n.attribute("id").and_then(|id| self.vector_colors.get(id));
                        Frame::digamma(em, color.copied())
                    } else {
                        return Err(format!("missing {ch}").into());
                    };
                    out.put(glyph, out.w, 0.);
                    if correction
                        && last
                        && let Some(id) = self.face.glyph_index(ch)
                        && let Some(extra) = self
                            .face
                            .tables()
                            .math
                            .and_then(|m| m.glyph_info)
                            .and_then(|g| g.italic_corrections)
                            .and_then(|c| c.get(id))
                    {
                        out.w += pt(extra.value);
                    }
                }
            }
            Kind::Space => {
                out.w = match n.attribute("width") {
                    Some("0.166667em") | None => em / 6.,
                    Some(v) => length(v, em, &self.face)?,
                };
                if let Some(h) = n.attribute("height") {
                    out.up = length(h, em, &self.face)?;
                }
                if let Some(d) = n.attribute("depth") {
                    out.down = length(d, em, &self.face)?;
                }
                if out.up < 0. || out.down < 0. {
                    return Err("negative strut extent".into());
                }
            }
            // Balance the empty side of a labelled arrow so the shaft aligns
            // with both endpoint centres, independently of the label width.
            Kind::Row if n.attribute("data-label-side").is_some() => {
                let [first, second] = args.as_slice() else {
                    return Err("invalid diagram edge".into());
                };
                let left = n.attribute("data-label-side") == Some("left");
                let (arrow, label) = if left {
                    (*second, *first)
                } else {
                    (*first, *second)
                };
                let arrow = self.layout(arrow, level)?;
                let label = self.layout(label, level)?;
                let side = label.w + em * 0.14;
                out.w = 2. * side + arrow.w;
                let x = if left { 0. } else { out.w - label.w };
                let y = (label.up - label.down) * 0.5 - axis;
                out.put(arrow, side, 0.);
                out.put(label, x, y);
            }
            Kind::Math | Kind::Row | Kind::Cell | Kind::Style => {
                let mut parts = Vec::new();
                let mut radius = em * 0.45;
                for &arg in &args {
                    if arg.attribute("fence") == Some("true") {
                        parts.push(None);
                        continue;
                    }
                    let b = self.layout(arg, level)?;
                    radius = radius.max(b.up - axis).max(b.down + axis);
                    parts.push(Some(b));
                }
                for ((&arg, b), pad) in args.iter().zip(parts).zip(spacing(&args, level, em)) {
                    out.w += pad;
                    if let Some(b) = b {
                        out.put(b, out.w, 0.);
                    } else {
                        let ch = arg
                            .text()
                            .and_then(|v| v.chars().next())
                            .ok_or("missing fence")?;
                        let height = (1.802 * radius).max(2. * radius - em * 0.5);
                        let b = self.stretch(ch, height, s)?.mark(arg);
                        let y = (b.up - b.down) / 2. - axis;
                        out.put(b, out.w, y);
                    }
                }
            }
            Kind::Fraction => {
                let a = self.layout(args[0], level + 1)?;
                let b = self.layout(args[1], level + 1)?;
                let ruled = n.attribute("linethickness") != Some("0");
                let thickness = if ruled {
                    pt(c.fraction_rule_thickness().value)
                } else {
                    0.
                };
                let (rise, drop, top, bottom) = if display {
                    (
                        c.fraction_numerator_display_style_shift_up(),
                        c.fraction_denominator_display_style_shift_down(),
                        c.fraction_num_display_style_gap_min(),
                        c.fraction_denom_display_style_gap_min(),
                    )
                } else {
                    (
                        c.fraction_numerator_shift_up(),
                        c.fraction_denominator_shift_down(),
                        c.fraction_numerator_gap_min(),
                        c.fraction_denominator_gap_min(),
                    )
                };
                let y1 = pt(rise.value).max(axis + thickness / 2. + pt(top.value) + a.down);
                let y2 = pt(drop.value).max(-axis + thickness / 2. + pt(bottom.value) + b.up);
                let pad = em * 0.12;
                out.w = a.w.max(b.w) + 2. * pad;
                if ruled {
                    out.rule(pad, -axis - thickness / 2., out.w - 2. * pad, thickness);
                }
                out.center(a, -y1);
                out.center(b, y2);
            }
            Kind::Padded => {
                let offset = length(
                    n.attribute("voffset").ok_or("missing vertical offset")?,
                    em,
                    &self.face,
                )?;
                let contents = self.layout(args[0], level)?;
                out.put(contents, 0., -offset);
            }
            Kind::Enclosure => {
                if n.attribute("notation") != Some("box") {
                    return Err("unknown enclosure".into());
                }
                let inner = self.layout(args[0], level)?;
                let t = pt(c.fraction_rule_thickness().value);
                let pad = em * 0.18 + t;
                let w = inner.w + 2. * pad;
                let top = -inner.up - pad;
                let h = inner.down + pad - top;
                out.put(inner, pad, 0.);
                out.rule(0., top, w, t);
                out.rule(0., top + h - t, w, t);
                out.rule(0., top, t, h);
                out.rule(w - t, top, t, h);
            }
            Kind::SquareRoot | Kind::Root => {
                let b = self.layout(args[0], level)?;
                let gap = pt(if display {
                    c.radical_display_style_vertical_gap()
                } else {
                    c.radical_vertical_gap()
                }
                .value);
                let t = pt(c.radical_rule_thickness().value);
                let goal = b.up + b.down + gap + t;
                let r = self.stretch('√', goal, s)?;
                let top = -b.up - gap - t - (r.up + r.down - goal).max(0.) / 2.;
                let mut start = 0.;
                if tag == Kind::Root {
                    let degree = self.layout(args[1], 3)?;
                    let before = pt(c.radical_kern_before_degree().value);
                    start = (before + degree.w + pt(c.radical_kern_after_degree().value)).max(0.);
                    let height = r.up + r.down;
                    let raised = f64::from(c.radical_degree_bottom_raise_percent()) / 100.;
                    let baseline = top + height * (1. - raised) - degree.down;
                    out.put(degree, before, baseline);
                }
                let x = start + r.w;
                let y = top + r.up;
                out.put(r, start, y);
                out.rule(x, top, b.w, t);
                out.put(b, x, 0.);
                out.up += pt(c.radical_extra_ascender().value);
            }
            Kind::Under if n.attribute("accentunder") == Some("true") => {
                let base = self.layout(args[0], level)?;
                let mark = if args[1].text() == Some("_") {
                    let mut line = Frame::default();
                    line.rule(0., 0., base.w, pt(c.underbar_rule_thickness().value));
                    line.mark(args[1])
                } else {
                    self.accent(args[1], base.w, s)?
                };
                let y = base.down + pt(c.underbar_vertical_gap().value) + mark.up;
                out.w = base.w.max(mark.w);
                out.center(base, 0.);
                out.center(mark, y);
            }
            Kind::Over if n.attribute("accent") == Some("true") => {
                let base = self.layout(args[0], level)?;
                let accent = self.accent(args[1], base.w, s)?;
                let gap = if args[1].text() == Some("‾") {
                    pt(c.overbar_vertical_gap().value)
                } else {
                    em * 0.045
                };
                out.w = base.w.max(accent.w);
                let rise = base.up + gap + accent.down;
                out.center(base, 0.);
                out.center(accent, -rise);
            }
            Kind::Subscript
            | Kind::Superscript
            | Kind::SubSup
            | Kind::Under
            | Kind::Over
            | Kind::UnderOver
            | Kind::MultiScripts => {
                let pre = tag == Kind::MultiScripts;
                if pre && !args[1].has_tag_name("mprescripts") {
                    return Err("expected mprescripts marker".into());
                }
                let below = if !matches!(tag, Kind::Superscript | Kind::Over) {
                    Some(self.layout(args[if pre { 2 } else { 1 }], script)?)
                } else {
                    None
                };
                let above = if pre
                    || matches!(
                        tag,
                        Kind::Superscript | Kind::SubSup | Kind::Over | Kind::UnderOver
                    ) {
                    Some(self.layout(args.last().unwrap(), script)?)
                } else {
                    None
                };
                let base = if args[0].attribute("stretchy") == Some("true")
                    && matches!(args[0].text(), Some("←" | "→" | "↔"))
                {
                    let width = below
                        .as_ref()
                        .map_or(0., |b| b.w)
                        .max(above.as_ref().map_or(0., |b| b.w))
                        + em * 0.5;
                    let minimum = args[0]
                        .attribute("data-arrow-width")
                        .map(|w| length(w, em, &self.face))
                        .transpose()?
                        .unwrap_or_default();
                    let arrow = self.accent(args[0], width.max(minimum), s)?;
                    let dy = -axis - arrow.down / 2.;
                    let mut aligned = Frame::default();
                    aligned.put(arrow, 0., dy);
                    aligned
                } else {
                    self.layout(args[0], level)?
                };
                // Movable limits stack only in display style. In fractions or
                // inline text they use the side-script placement metrics.
                let limits = matches!(tag, Kind::Under | Kind::Over | Kind::UnderOver)
                    && (display || args[0].attribute("movablelimits") != Some("true"));
                if limits {
                    out.w = base
                        .w
                        .max(above.as_ref().map_or(0., |b| b.w))
                        .max(below.as_ref().map_or(0., |b| b.w));
                    if let Some(b) = below {
                        let y = base.down
                            + (pt(c.lower_limit_gap_min().value) + b.up)
                                .max(pt(c.lower_limit_baseline_drop_min().value));
                        out.center(b, y);
                    }
                    if let Some(b) = above {
                        let y = base.up
                            + (pt(c.upper_limit_gap_min().value) + b.down)
                                .max(pt(c.upper_limit_baseline_rise_min().value));
                        out.center(b, -y);
                    }
                    out.center(base, 0.);
                } else {
                    let x = base.w;
                    let integral =
                        matches!(args[0].text(), Some("∫" | "∬" | "∭" | "∮" | "∯" | "∰"));
                    let sup = pt(c.superscript_shift_up().value)
                        .max(base.up - pt(c.superscript_baseline_drop_max().value))
                        .max(
                            above
                                .as_ref()
                                .map_or(0., |b| b.down + pt(c.superscript_bottom_min().value)),
                        );
                    let mut sub = pt(c.subscript_shift_down().value)
                        .max(base.down + pt(c.subscript_baseline_drop_min().value))
                        .max(
                            below
                                .as_ref()
                                .map_or(0., |b| b.up - pt(c.subscript_top_max().value)),
                        );
                    if let (Some(a), Some(b)) = (&above, &below) {
                        sub = sub.max(a.down + b.up + pt(c.sub_superscript_gap_min().value) - sup);
                    }
                    let gap = pt(c.space_after_script().value);
                    if pre {
                        let width = below
                            .as_ref()
                            .map_or(0., |b| b.w)
                            .max(above.as_ref().map_or(0., |b| b.w));
                        out.put(Frame::default().mark(args[1]), width, 0.);
                        if let Some(b) = below {
                            let dx = width - b.w;
                            out.put(b, dx, sub);
                        }
                        if let Some(b) = above {
                            let dx = width - b.w;
                            out.put(b, dx, -sup);
                        }
                        out.put(base, width + gap, 0.);
                    } else {
                        out.put(base, 0., 0.);
                        if let Some(b) = below {
                            out.put(b, if integral { x - em * 0.42 } else { x }, sub);
                        }
                        if let Some(b) = above {
                            out.put(b, x, -sup);
                        }
                        out.w += gap;
                    }
                }
            }
            Kind::Table => out = self.table(n, level, None)?,
            _ => return Err(format!("unsupported element {tag:?}").into()),
        }
        Ok(out.mark(n))
    }
}

pub(crate) fn layout(
    face: Face<'_>,
    math: Elem,
    em: f64,
    width: Option<f64>,
) -> Result<(Frame, BTreeMap<u16, GlyphDefinition>)> {
    if !em.is_finite() || em <= 0. {
        return Err("invalid math em".into());
    }
    let c = face
        .tables()
        .math
        .and_then(|m| m.constants)
        .ok_or("font lacks MATH")?;
    let mut ids = HashSet::new();
    let mut vector_colors = BTreeMap::new();
    let mut stack = vec![(math, None)];
    while let Some((elem, inherited)) = stack.pop() {
        let id = elem.attribute("id").ok_or("missing ID")?;
        let local = elem.attribute("mathcolor");
        if let Some(color) = local
            && (color.len() != 7
                || !color.starts_with('#')
                || !color[1..].bytes().all(|c| c.is_ascii_hexdigit()))
        {
            return Err("invalid math colour".into());
        }
        let color = local.or(inherited);
        if let Some(value) = color
            && elem.text().is_some_and(|text| text.contains('ϝ'))
        {
            vector_colors.insert(id, value);
        }
        stack.extend(elem.children.iter().map(|child| (child, color)));
        if id.is_empty()
            || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || !ids.insert(id)
        {
            return Err("invalid or duplicate ID".into());
        }
    }

    let mut engine = Engine {
        inherited: None,
        vector_colors,
        face,
        c,
        em,
        defs: BTreeMap::new(),
    };
    let frame = engine.layout(math, u8::from(math.attribute("display") == Some("inline")))?;
    let frame = if let Some(limit) = width.filter(|&w| frame.w > w) {
        if math.attribute("display") == Some("inline") {
            return Err("inline math exceeds available width".into());
        }
        engine.break_display(math, limit)?
    } else {
        frame
    };
    Ok((frame, engine.defs))
}

// Break only the outer horizontal list. Fractions, grouped expressions, matrices,
// and explicit delimiter pairs remain atomic. Geometry and SVG share each frame.
mod breaks;
mod table;
