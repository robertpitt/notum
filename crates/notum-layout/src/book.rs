//! Separate logical index and outline links from printed page numbers. Reserve digits
//! during the ordinary line break pass so replacing the numbers cannot move
//! a target, even in a balanced multicolumn region.
use super::*;

/// Only the last line of an outline entry receives a page number.
#[derive(Clone)]
pub(super) struct Locator {
    pub target: String,
    pub start: f64,
    pub baseline: f64,
}

impl Locator {
    fn finish(&self, fonts: &mut Fonts, line: &Row, page: usize, inline: &Inline) -> Result<Row> {
        let number = page.to_string();
        let size = inline.theme.style("p").sz;
        let (width, glyphs, ink) = fonts.shared_word(0, &number, size)?;
        let x = notum_page::precision::<3>(line.w - width);
        if x < self.start {
            return Err("outline page number exceeds reserved width".into());
        }
        let accent = inline
            .link_color
            .map_or_else(|| inline.theme.accent().to_owned(), |c| c.to_string());
        let mut result = line.clone();
        // A single dotted stroke keeps the leader out of extracted text.
        // Start each line on the same grid, measured from the right edge.
        let color = inline.theme.ink();
        let weight = size * 0.095;
        let step = size * 0.4;
        let end = x - size * 0.5;
        // Extend slightly beyond the last dot so both painters include it.
        let length = ((end - self.start - size * 0.5) / step).max(0.).floor() * step + 0.1;
        let left = end - length;
        let y = self.baseline - weight / 2.;
        let target = &self.target;
        let baseline = self.baseline;
        if !line.svg.is_empty() {
            result.svg = format!(
                r#"{body}<path data-role="leaders" transform="translate({left} 0)" d="M0 {y}H{length}" stroke="{color}" stroke-width="{weight}" stroke-linecap="round" stroke-dasharray="0 {step}"/><a href="DEST:{target}:" fill="{accent}"><g transform="translate({x} {baseline})">{glyphs}</g></a>"#,
                body = line.svg
            ).into();
        }
        if fonts.printing() {
            result.ink.put(
                left,
                0.,
                Drawing::one(Paint::Rule {
                    y,
                    length,
                    color,
                    weight,
                    dot_spacing: Some(step),
                }),
            );
        }
        result.ink.put(x, baseline, ink.fill(accent).link(target));
        write!(result.text, " {number}")?;
        result.links.push(target.clone());
        Ok(result)
    }
}

pub(super) fn reserve(mut words: Vec<Word<'_>>) -> Vec<Word<'_>> {
    for w in &mut words {
        if w.link.is_some() {
            w.text = if w.text.ends_with(',') {
                "000000,"
            } else {
                "000000"
            }
            .into();
        }
    }
    words
}

pub(super) fn resolve(
    fonts: &mut Fonts,
    placed: &[Placement<'_>],
    measures: &[regions::Settings],
    theme: Theme,
    language: Option<&str>,
    link_color: Option<notum_parser::Rgb>,
    grid: Option<f64>,
) -> Result<Vec<(usize, Row)>> {
    let mut starts = BTreeMap::new();
    for r in placed {
        starts.entry(r.line.id.as_str()).or_insert(r.page);
    }
    let inline = Inline {
        theme,
        link_color,
        language,
        grid,
        ..Inline::default()
    };
    let mut resolved = Vec::new();
    for (at, r) in placed.iter().enumerate() {
        let line = r.line;
        if let Some(locator) = &line.locator {
            let page = starts
                .get(locator.target.as_str())
                .ok_or_else(|| format!("unplaced outline target {}", locator.target))?;
            resolved.push((at, locator.finish(fonts, line, *page, &inline)?));
            continue;
        }
        if line.kind != "index-entry" || line.links.is_empty() {
            continue;
        }
        // The only linked words in an index row are its trailing locators.
        // Use the actual fragment (a CJK term can split within a word).
        let mut words = plain(&line.text);
        let first = words
            .len()
            .checked_sub(line.links.len())
            .ok_or("invalid index row")?;
        for (word, target) in words[first..].iter_mut().zip(&line.links) {
            let page = starts
                .get(target.as_str())
                .ok_or_else(|| format!("unplaced index target {target}"))?;
            let comma = if word.text.ends_with(',') { "," } else { "" };
            word.text = format!("{page}{comma}").into();
            word.link = Some(target.clone());
        }
        let layout = measures[r.page - 1].layout;
        let wide = layout.width - 2. * layout.margin;
        let mut rows = compose(
            fonts,
            &line.id,
            &line.kind,
            words,
            if r.col == 0 { wide } else { r.measure },
            &inline,
        )?;
        if rows.len() != 1 {
            return Err("index page number exceeds reserved width".into());
        }
        let mut row = rows.remove(0);
        row.line = line.line;
        row.words = line.words.clone();
        row.h = line.h;
        resolved.push((at, row));
    }
    Ok(resolved)
}
