use super::article_v1::TextStyle;
use super::words::Insert;
use super::{Fonts, Result, Row, Theme, Word, display, plain, row};
use notum_page::{Drawing, fixed};
use std::{borrow::Cow, fmt::Write};

const FIRST_INDENT: f64 = 15.;

#[derive(Default)]
struct Token<'a> {
    ink: Drawing,
    word: Cow<'a, str>,
    w: f64,
    svg: std::sync::Arc<str>,
    link: Option<String>,
    up: f64,
    down: f64,
    forced: bool,
    note: Option<(String, String)>,
    embedded_links: Vec<String>,
}
impl Token<'_> {
    fn write_svg(&self, svg: &mut String, x: f64, rtl: bool, accent: &str) -> std::fmt::Result {
        if let Some(link) = &self.link {
            if link.starts_with("https://") {
                write!(svg, r#"<a href="{}" fill="{accent}">"#, super::esc(link))?;
            } else {
                write!(svg, r#"<a href="DEST:{link}:" fill="{accent}">"#)?;
            }
        }
        svg.push_str("<g");
        if rtl {
            write!(svg, r#" data-logical="{}""#, super::esc(&self.word))?;
        }
        write!(svg, r#" transform="translate({} 0)">"#, fixed::<3>(x))?;
        svg.push_str(&self.svg);
        svg.push_str("</g>");
        if self.link.is_some() {
            svg.push_str("</a>");
        }
        if let Some((_, anchor)) = &self.note {
            write!(
                svg,
                r#"<g transform="translate({} 0)">{anchor}</g>"#,
                fixed::<3>(x)
            )?;
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Inline<'a> {
    pub theme: Theme,
    pub link_color: Option<notum_parser::Rgb>,
    pub text_align: Option<notum_parser::TextAlign>,
    pub indent: bool,
    pub outline: bool,
    pub leading_pt: Option<f64>,
    pub skip_svg: bool,
    pub reservations: Option<&'a std::collections::HashMap<&'a str, f64>>,
    pub tracks: Option<(&'a super::tracks::Tracks, &'a super::Block)>,
    pub language: Option<&'a str>,
    pub font: &'a [u8],
    pub face: Option<usize>,
    pub size_pt: Option<f64>,
    pub color: Option<notum_parser::Rgb>,
    pub list_depth: u8,
    pub space_after_pt: Option<f64>,
    pub optical_limit: f64,
    pub grid: Option<f64>,
    /// Available height when an automatic table can use the long edge.
    pub table_height: Option<f64>,
    pub entry_styles: &'a [notum_citations::StyledRun],
    pub dropcap: Option<u8>,
    pub hyphenate: bool,
    pub note: Option<(&'a str, &'a str)>,
}

pub(super) fn lines(
    fonts: &mut Fonts,
    id: &str,
    kind: &str,
    text: &str,
    width: f64,
    theme: Theme,
) -> Result<Vec<Row>> {
    compose(
        fonts,
        id,
        kind,
        plain(text),
        width,
        &Inline {
            theme,
            ..Default::default()
        },
    )
}

/// Protrusion expressed as a fraction of the em. The widest permitted
/// movement is one half of the inter-column gap, or the page margin.
fn optical_edges(line: &[Token], em: f64, limit: f64) -> (f64, f64) {
    if limit <= 0. {
        return (0., 0.);
    }
    let left = match line[0].word.chars().next() {
        Some('“' | '‘' | '«' | '"') => 0.18,
        Some('(' | '[') => 0.12,
        _ => 0.,
    };
    let last = &line[line.len() - 1];
    let right = if last.note.is_some() {
        0.
    } else {
        match last.word.chars().next_back() {
            Some('.' | ',' | '”' | '’' | '»' | '"') => 0.18,
            Some(':' | ';' | ')' | ']' | '!' | '?') => 0.12,
            _ => 0.,
        }
    };
    ((left * em).min(limit), (right * em).min(limit))
}

fn shape_words<'a>(
    fonts: &mut Fonts,
    words: Vec<Word<'a>>,
    inline: &Inline,
    font: usize,
    sz: f64,
    width: f64,
    prose: bool,
) -> Result<(Vec<Token<'a>>, f64)> {
    let space = fonts.word_width(font, " ", sz)?;
    let mut tokens = Vec::with_capacity(words.len());
    // CSL style boundaries can divide a word from its punctuation. Preserve
    // the original visible label and apply the face at each word's start.
    let mut entry_faces = inline.entry_styles.iter().flat_map(|run| {
        let face = if run.bold {
            1
        } else if run.italic {
            2
        } else {
            0
        };
        run.text
            .chars()
            .filter(|c| !c.is_whitespace())
            .map(move |_| face)
    });
    let mut consumed = if inline.indent { FIRST_INDENT } else { 0. };
    let mut breaks = Vec::new();
    for token in words {
        let mut face = token.face.unwrap_or(font);
        if !inline.entry_styles.is_empty() {
            face = entry_faces.next().unwrap_or(font);
            for _ in token.text.chars().skip(1) {
                entry_faces.next();
            }
        }
        let mut t = if !token.inserts.is_empty() {
            compound_word(fonts, token, face, sz, inline)?
        } else {
            let link = token.link;
            let word = token.text;
            let stripped = word.contains('\u{ad}').then(|| word.replace('\u{ad}', ""));
            let plain = stripped.as_deref().unwrap_or(&word);
            let (w, svg, ink) = fonts.shared_word(face, plain, sz)?;
            if w > width && link.is_none() {
                if inline.hyphenate {
                    notum_hyphen::breaks(&word, &mut breaks);
                }
                if !breaks.is_empty() || stripped.is_some() || word.chars().any(is_cjk) {
                    break_long(fonts, &word, &breaks, face, sz, width, &mut tokens)?;
                    consumed = tokens.last().map_or(0., |t| t.w + space);
                    continue;
                }
            }
            Token {
                ink,
                word: stripped.map_or(word, Cow::Owned),
                w,
                svg,
                link,
                ..Token::default()
            }
        };
        // If the next word would leave a sizeable hole, try the latest
        // legal English breakpoint which fits. Never break through a link.
        if inline.hyphenate
            && prose
            && inline.dropcap.is_none()
            && !tokens.is_empty()
            && consumed + t.w > width
            && consumed > 0.
            && width - consumed > sz * 1.5
            && t.link.is_none()
            && t.embedded_links.is_empty()
            && t.up == 0.
            && t.word.len() >= 6
        {
            notum_hyphen::breaks(&t.word, &mut breaks);
            for &pos in breaks.iter().rev() {
                let (left, right) = t.word.split_at(pos);
                let (w, svg, ink) = fonts.shared_word(face, &format!("{left}-"), sz)?;
                if consumed + w <= width {
                    tokens.push(Token {
                        ink,
                        word: Cow::Owned(left.to_owned()),
                        w,
                        svg,
                        forced: true,
                        ..Token::default()
                    });
                    (t.w, t.svg, t.ink) = fonts.shared_word(face, right, sz)?;
                    t.word = Cow::Owned(right.to_owned());
                    consumed = 0.;
                    break;
                }
            }
        }
        if consumed + t.w > width {
            consumed = 0.;
        }
        consumed += t.w + space;
        tokens.push(t);
    }
    Ok((tokens, space))
}

pub(super) fn compose(
    fonts: &mut Fonts,
    id: &str,
    kind: &str,
    words: Vec<Word<'_>>,
    width: f64,
    inline: &Inline,
) -> Result<Vec<Row>> {
    let TextStyle {
        font,
        sz,
        leading,
        color,
    } = inline.theme.style(kind);
    let accent = inline
        .link_color
        .map_or(Cow::Borrowed(inline.theme.accent()), |v| {
            Cow::Owned(v.to_string())
        });
    let classic = inline.theme == Theme::Default;
    let after = inline
        .space_after_pt
        .unwrap_or_else(|| inline.theme.space_after(kind));
    let color = inline
        .color
        .map_or(Cow::Borrowed(color), |c| Cow::Owned(c.to_string()));
    let font = inline.face.unwrap_or(font);
    let (sz, leading) = inline.size_pt.map_or((sz, leading), |size| {
        (size, size * if classic { 1.2 } else { 1.26 })
    });
    let leading = inline.leading_pt.unwrap_or(leading);
    let first_face = words.first().and_then(|w| w.face).unwrap_or(font);
    let first_is_compound = words.first().is_some_and(|w| !w.inserts.is_empty());
    let list_inset = f64::from(inline.list_depth) * 14.;
    let locator = if inline.outline {
        fonts.word_width(0, "000000", sz)? + sz
    } else {
        0.
    };
    let inset_width = list_inset + locator;
    let safe_width = inline.tracks.map_or(width, |(t, _)| t.narrowest()) - inset_width;
    let width = width - inset_width;
    if width <= 0. && inline.tracks.is_none() {
        if inline.outline {
            return Err(format!("no room for a page number in outline entry {id}").into());
        }
        return Err(format!("no room for nested list item {id}").into());
    }
    let (mut tokens, space) = shape_words(fonts, words, inline, font, sz, safe_width, kind == "p")?;
    let mut target = None;
    if inline.outline {
        let first = tokens.first_mut().ok_or("empty outline entry")?;
        target = Some(first.link.clone().ok_or("missing outline destination")?);
        // Keep one- and two-digit headings on a common title edge.
        first.w = first.w.max(1.5 * sz);
    }
    let cap_rows = usize::from(inline.dropcap.unwrap_or(0));
    let step = inline.grid.map_or(leading, |g| super::snap(leading, g));
    let mut inset = 0.;
    let mut initial = String::new();
    let mut cap = Drawing::default();
    let mut note_ink = Drawing::default();
    if cap_rows > 0 {
        let first = tokens.first_mut().ok_or("empty paragraph")?;
        let ch = first
            .word
            .chars()
            .next()
            .filter(|c| c.is_alphabetic() && first.link.is_none() && !first_is_compound)
            .ok_or("dropcap needs a paragraph starting with a letter")?;
        let descent = step * (cap_rows - 1) as f64;
        let (width, svg, ink) = fonts.shared_word(1, &ch.to_string(), sz + descent / 0.686)?;
        let cap_color = inline.theme.accent();
        cap.put(0., descent, ink.fill(cap_color));
        inset = width + 3.;
        (first.w, first.svg, first.ink) =
            fonts.shared_word(first_face, &first.word[ch.len_utf8()..], sz)?;
        initial = format!(
            r#"<g data-role="dropcap" fill="{cap_color}" transform="translate(0 {descent})">{svg}</g>"#
        );
    }
    let last = tokens
        .last_mut()
        .ok_or_else(|| format!("empty block {id}"))?;
    if let Some((note, number)) = inline.note {
        let (width, mark, ink) = fonts.shared_word(0, number, sz * 0.7)?;
        note_ink.put(last.w, -sz * 0.4, ink.fill(accent.clone()).link(note));
        let anchor = format!(
            r#"<a href="DEST:{note}:" fill="{accent}"><g transform="translate({} {})">{mark}</g></a>"#,
            last.w,
            -sz * 0.4
        );
        last.w += width;
        last.note = Some((note.into(), anchor));
    }
    if inline.tracks.is_none()
        && let Some(t) = tokens.iter().find(|t| t.w > width)
    {
        return Err(format!("overfull {id}: {}", t.word).into());
    }
    // A short column can fit an unbreakable first word only without
    // indentation. Keep its full measure in that case.
    let first_indent = if inline.indent && tokens[0].w + FIRST_INDENT <= safe_width {
        FIRST_INDENT
    } else {
        0.
    };
    let optimal = inline.grid.is_some() && kind == "p";
    let marker = tokens[0].w + space;
    let hanging = if matches!(kind, "ordered-item" | "unordered-item")
        || (inline.outline
            && tokens.len() > 1
            && tokens[1..].iter().all(|t| t.w + marker <= safe_width))
    {
        marker
    } else {
        0.
    };
    let mut breaks = Vec::new();
    let mut track_lines = Vec::new();
    if let Some((tracks, block)) = inline.tracks {
        let measure = |start: usize, line: usize, width: f64| {
            let width = width - inset_width;
            let indent = if line < cap_rows {
                inset
            } else if line == 0 {
                first_indent
            } else {
                hanging
            };
            let mut end = start;
            let mut used = indent;
            for t in &tokens[start..] {
                if used + t.w > width + 0.0001 {
                    break;
                }
                end += 1;
                used += t.w + space;
                if t.forced {
                    break;
                }
            }
            let chunk = &tokens[start..end];
            let (_, mut height) = line_metrics(chunk, sz, leading, inline);
            if end == tokens.len() {
                height += after + cap_rows.saturating_sub(line + 1) as f64 * step;
            }
            if let Some(notes) = inline.reservations {
                height += chunk
                    .iter()
                    .flat_map(|t| &t.embedded_links)
                    .filter_map(|id| notes.get(id.as_str()))
                    .sum::<f64>();
            }
            (end, height)
        };
        track_lines = tracks.wrap(block, cap_rows, tokens.len(), measure, &mut breaks)?;
    } else if first_indent > 0. {
        breaks = greedy_lines(&tokens, width - first_indent, space, 1);
    } else if hanging > 0. {
        breaks = greedy_lines(&tokens, width, space, 1);
        let first = breaks[0];
        if first == 1 || tokens[first..].iter().any(|t| t.w > width - hanging) {
            return Err(format!("overfull list item {id}").into());
        }
    } else if cap_rows > 0 {
        let narrow = width - inset;
        if narrow <= 0. {
            return Err("dropcap exceeds column width".into());
        }
        breaks = greedy_lines(&tokens, narrow, space, cap_rows);
        if tokens[..*breaks.last().ok_or("empty paragraph")?]
            .iter()
            .any(|t| t.w > narrow)
        {
            return Err("word exceeds space beside dropcap".into());
        }
    }
    let used = breaks.last().copied().unwrap_or_default();
    if used == 0 {
        breaks = boundaries(&tokens, width, space, optimal);
    } else if used < tokens.len() {
        breaks.extend(
            boundaries(&tokens[used..], width - hanging, space, optimal)
                .into_iter()
                .map(|end| used + end),
        );
    }
    let n = breaks.len();
    let direction = notum_fonts::ParagraphOrder::new(tokens.iter().map(|t| t.word.as_ref()));
    let optical_limit = if direction.rtl() {
        0.
    } else {
        inline.optical_limit
    };
    let mut word_start = 0;
    let mut source_word = 0;
    let mut rows = Vec::with_capacity(n);
    let heading = matches!(
        kind,
        "chapter"
            | "appendix"
            | "index"
            | "section"
            | "subsection"
            | "subsubsection"
            | "bibliography"
    );
    for (i, end) in breaks.into_iter().enumerate() {
        let chunk = &mut tokens[word_start..end];
        let indent = if i < cap_rows {
            inset
        } else if i > 0 {
            hanging
        } else {
            first_indent
        };
        let (left, right) = optical_edges(chunk, sz, optical_limit);
        let left = if indent > 0. { 0. } else { left };
        let (width, advances) = track_lines
            .get(i)
            .map_or((width, 0), |&(w, advances)| (w - inset_width, advances));
        let full_width = width + inset_width;
        let width = width - indent + left + right;
        let letters: f64 = chunk.iter().map(|t| t.w).sum();
        let gaps = chunk.len() - 1;
        let justify = inline.text_align.is_none()
            && i + 1 < n
            && gaps > 0
            && matches!(kind, "p" | "theorem" | "proof" | "abstract")
            && (width - letters) / (gaps as f64) < space * 1.85;
        let gap = if justify {
            (width - letters) / (gaps as f64)
        } else {
            space
        };
        let w = letters + gap * gaps as f64;
        let (extra_up, height) = line_metrics(chunk, sz, leading, inline);
        let before = if classic && heading && i == 0 {
            12.
        } else {
            0.
        };
        let baseline = sz + extra_up + before + if heading && !classic { 4. } else { 0. };
        let mut svg = String::new();
        if !inline.skip_svg {
            svg.reserve(64 + chunk.iter().map(|t| t.svg.len() + 40).sum::<usize>());
            svg.push_str("<g");
            if direction.rtl() {
                svg.push_str(r#" data-direction="rtl""#);
            }
            if let Some(lang) = inline.language {
                write!(svg, r#" lang="{}""#, super::esc(lang))?;
            }
            if chunk.last().is_some_and(|t| t.forced) {
                svg.push_str(r#" data-continues="word""#);
            }
            if left > 0. || (justify && right > 0.) {
                let protrusion = if justify { right } else { 0. };
                write!(svg, r#" data-optical="{left:.3} {protrusion:.3}""#)?;
            }
            write!(
                svg,
                r#" fill="{color}" transform="translate(0 {baseline})">"#
            )?;
            if i == 0 {
                svg.push_str(&initial);
            }
        }
        let mut ink = std::mem::take(&mut cap);
        let mut links = vec![];
        let mut x = list_inset + indent - left;
        let align = inline.text_align.or_else(|| {
            (classic && matches!(kind, "title" | "byline" | "caption"))
                .then_some(notum_parser::TextAlign::Center)
        });
        if align.is_none() && direction.rtl() {
            if i == 0 {
                x -= first_indent;
            }
            x += (width - w).max(0.);
        }
        let indices = direction.line(word_start, chunk.len());
        word_start = end;
        for index in indices {
            let t = &mut chunk[index];
            let rtl = !t.word.is_ascii() && t.word.chars().any(notum_fonts::rtl_character);
            if fonts.printing() {
                let mut piece = std::mem::take(&mut t.ink);
                if !direction.rtl() && (t.forced || rtl) {
                    piece = piece.actual(&t.word);
                }
                if let Some(link) = &t.link {
                    piece = piece.fill(accent.clone()).link(link);
                }
                let placed_x = notum_page::precision::<3>(x);
                ink.put(placed_x, 0., piece);
                if t.note.is_some() {
                    ink.put(placed_x, 0., std::mem::take(&mut note_ink));
                }
            }
            if let Some(link) = &t.link
                && !link.starts_with("https://")
            {
                links.push(link.clone());
            }
            links.append(&mut t.embedded_links);
            if let Some((note, _)) = &t.note {
                links.push(note.clone());
            }
            if !inline.skip_svg {
                t.write_svg(&mut svg, x, rtl, &accent)?;
            }
            x += t.w + gap;
        }
        if !inline.skip_svg {
            svg.push_str("</g>");
        }
        let extra = before + if i + 1 == n { after } else { 0. };
        // Keep labels in logical order even if paint order changed.
        let mut text =
            String::with_capacity(gaps + chunk.iter().map(|t| t.word.len()).sum::<usize>());
        for (index, t) in chunk.iter().enumerate() {
            if index > 0 {
                text.push(' ');
            }
            text.push_str(&t.word);
        }
        let mut r = row(
            id,
            kind,
            text,
            w + list_inset + indent - left,
            height
                + extra
                + if i + 1 == n {
                    cap_rows.saturating_sub(n) as f64 * step
                } else {
                    0.
                },
            svg,
        );
        r.x_offset = (width - w).max(0.)
            * match align {
                Some(notum_parser::TextAlign::Center) => 0.5,
                Some(notum_parser::TextAlign::Right) => 1.,
                _ => 0.,
            };
        if i + 1 == n
            && let Some(target) = target.take()
        {
            r.locator = Some(Box::new(super::book::Locator {
                target,
                start: r.w,
                baseline,
            }));
            r.w = full_width;
        }
        r.track_break = advances;
        if justify {
            r.protrusion = right;
        }
        // A discretionary hyphen or CJK split leaves the source word
        // open. Both visual fragments refer to that same authored token.
        let first_word = source_word;
        source_word += chunk.iter().filter(|token| !token.forced).count();
        r.words = first_word..source_word + usize::from(chunk.last().is_some_and(|t| t.forced));
        if fonts.printing() {
            let mut line = ink.fill(color.clone());
            if direction.rtl() {
                line = line.actual(&r.text);
            }
            r.ink.put(0., baseline, line);
            r.language = inline.language.map(str::to_owned);
        }
        // Index page numbers are resolved after pagination, in logical order.
        r.links = if kind == "index-entry" && direction.rtl() {
            chunk.iter().filter_map(|t| t.link.clone()).collect()
        } else {
            links
        };
        r.keep = (i + 1 < cap_rows && i + 1 < n)
            || heading
            || (matches!(kind, "theorem" | "proof") && i == 0 && n > 1)
            || (i + 1 < n
                && (kind == "entry" || (optimal && n <= 4) || (n >= 4 && (i == 0 || i + 2 == n))));
        rows.push(r);
    }
    Ok(rows)
}

fn line_metrics(chunk: &[Token], sz: f64, leading: f64, inline: &Inline) -> (f64, f64) {
    let up = chunk.iter().map(|t| t.up).fold(sz, f64::max);
    let down = chunk.iter().map(|t| t.down).fold(leading - sz, f64::max);
    let extra_up = inline.grid.map_or(up - sz, |g| ((up - sz) / g).ceil() * g);
    // Mixed-size prose shares the article body baseline in flowing tracks.
    // Allow the normal ascender clearance and reserve any additional descent.
    if inline.tracks.is_some()
        && let Some(g) = inline.grid
    {
        let base = inline.theme.style("p").sz;
        let shift = base + ((sz * 0.8 - base) / g).ceil() * g - sz;
        return (extra_up + shift, leading.max(sz + down + shift) + extra_up);
    }
    (extra_up, leading.max(sz + down) + extra_up)
}

fn is_cjk(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{20000}'..='\u{2ffff}')
}

// A discretionary hyphen adds ink only at an actual break. Keep it out of
// the logical line label, just like a CJK inter-character line opportunity.
fn break_long(
    fonts: &mut Fonts,
    word: &str,
    breaks: &[usize],
    face: usize,
    sz: f64,
    width: f64,
    tokens: &mut Vec<Token>,
) -> Result<()> {
    if !breaks.is_empty() {
        // Keep dictionary offsets in the original word. A break adds a
        // visible hyphen only if this piece actually ends a line.
        let mut start = 0;
        let pieces = breaks.iter().copied().chain([word.len()]).map(|end| {
            let piece = &word[start..end];
            start = end;
            (piece, end < word.len())
        });
        return fit_pieces(fonts, pieces, face, sz, width, tokens);
    }
    // Keep closing punctuation with the previous ideograph and opening
    // punctuation with the next one. Preserve Latin and numeric sequences.
    let mut start = 0;
    let pieces = word.char_indices().filter_map(|(i, c)| {
        let end = i + c.len_utf8();
        let next = word[end..].chars().next();
        let legal = next.is_none_or(|d| {
            (is_cjk(c) || is_cjk(d) || "，。！？：；、".contains(c))
                && !"（【《「『“‘".contains(c)
                && !"，。！？：；、）】》」』”’".contains(d)
                && !matches!(d,'\u{300}'..='\u{36f}' | '\u{fe00}'..='\u{fe0f}')
        });
        if c != '\u{ad}' && !legal {
            return None;
        }
        let piece = &word[start..end];
        start = end;
        Some((piece.trim_end_matches('\u{ad}'), piece.ends_with('\u{ad}')))
    });
    fit_pieces(fonts, pieces, face, sz, width, tokens)
}

fn fit_pieces<'a>(
    fonts: &mut Fonts,
    pieces: impl Iterator<Item = (&'a str, bool)>,
    face: usize,
    sz: f64,
    width: f64,
    tokens: &mut Vec<Token>,
) -> Result<()> {
    let mut current = String::new();
    let mut advance = 0.;
    let mut pieces = pieces.peekable();
    let mut previous_soft = false;
    while let Some((raw, soft)) = pieces.next() {
        let pw = fonts.word_width(face, raw, sz)?;
        let hyphen = if soft && pieces.peek().is_some() {
            fonts.word_width(face, "-", sz)?
        } else {
            0.
        };
        if !current.is_empty() && advance + pw + hyphen > width {
            let (w, svg, ink) = if previous_soft {
                fonts.shared_word(face, &format!("{current}-"), sz)?
            } else {
                fonts.shared_word(face, &current, sz)?
            };
            tokens.push(Token {
                ink,
                word: Cow::Owned(std::mem::take(&mut current)),
                w,
                svg,
                forced: true,
                ..Token::default()
            });
            advance = 0.;
        }
        previous_soft = soft;
        current.push_str(raw);
        advance += pw;
    }
    let (w, svg, ink) = fonts.shared_word(face, &current, sz)?;
    tokens.push(Token {
        ink,
        word: Cow::Owned(current),
        w,
        svg,
        ..Token::default()
    });
    Ok(())
}

pub(super) fn cell_width(
    fonts: &mut Fonts,
    word: Word<'_>,
    header: bool,
    inline: &Inline<'_>,
) -> Result<f64> {
    let mut style = inline
        .theme
        .style(if header { "table-head" } else { "cell" });
    style.sz = inline.size_pt.unwrap_or(style.sz);
    let face = word.face.or(inline.face).unwrap_or(style.font);
    if word.inserts.is_empty() {
        Ok(fonts.word_width(face, &word.text, style.sz)?)
    } else {
        Ok(compound_word(fonts, word, face, style.sz, inline)?.w)
    }
}

fn compound_word(
    fonts: &mut Fonts,
    input: Word<'_>,
    face: usize,
    sz: f64,
    inline: &Inline,
) -> Result<Token<'static>> {
    let accent = inline
        .link_color
        .map_or(Cow::Borrowed(inline.theme.accent()), |v| {
            Cow::Owned(v.to_string())
        });
    let mut token = Token::default();
    let mut svg = String::new();
    let mut cursor = 0;
    if let Some(target) = &input.link
        && !target.starts_with("https://")
    {
        token.embedded_links.push(target.clone());
    }
    for (end, insert) in input
        .inserts
        .into_iter()
        .map(|(end, xml)| (end, Some(xml)))
        .chain([(input.text.len(), None)])
    {
        let plain = &input.text[cursor..end];
        cursor = end;
        if !plain.is_empty() {
            let (w, s, ink) = fonts.shared_word(face, plain, sz)?;
            if let Some(target) = &input.link {
                if target.starts_with("https://") {
                    write!(svg, r#"<a href="{}" fill="{accent}">"#, super::esc(target))?;
                } else {
                    write!(svg, r#"<a href="DEST:{target}:" fill="{accent}">"#)?;
                }
                token
                    .ink
                    .put(token.w, 0., ink.fill(accent.clone()).link(target));
            } else {
                token.ink.put(token.w, 0., ink);
            }
            write!(svg, r#"<g transform="translate({} 0)">{s}</g>"#, token.w)?;
            if input.link.is_some() {
                svg.push_str("</a>");
            }
            token.w += w;
            token.word.to_mut().push_str(plain);
        }
        let xml = match insert {
            None => break,
            Some(Insert::Formula(xml)) => xml,
            Some(Insert::Footnote(n)) => {
                let target = format!("footnote-{n}");
                let (w, mark, ink) = fonts.shared_word(0, &n.to_string(), sz * 0.7)?;
                token
                    .ink
                    .put(token.w, -sz * 0.4, ink.fill(accent.clone()).link(&target));
                write!(
                    svg,
                    r#"<a href="DEST:{target}:" fill="{accent}"><g transform="translate({} {})">{mark}</g></a>"#,
                    token.w,
                    -sz * 0.4
                )?;
                token.w += w;
                token.embedded_links.push(target);
                continue;
            }
        };
        let expr = display::from_tree(inline.font, xml, sz, None)?;
        if !inline.skip_svg {
            write!(
                svg,
                r#"<g data-role="inline-math" transform="translate({} {})">{}</g>"#,
                token.w, -expr.up, expr.svg
            )?;
        }
        if fonts.printing() {
            token
                .ink
                .put(token.w, -expr.up, expr.ink.actual(&expr.text));
        }
        token.w += expr.w;
        token.up = token.up.max(expr.up);
        token.down = token.down.max(expr.down);
        token.word.to_mut().push_str(&expr.text);
    }
    token.svg = svg.into();
    Ok(token)
}

fn is_citation(t: &Token) -> bool {
    t.link
        .as_deref()
        .is_some_and(|link| link.starts_with("bib-"))
}

fn boundaries(tokens: &[Token], width: f64, space: f64, optimal: bool) -> Vec<usize> {
    if optimal {
        optimal_breaks(tokens, width, space)
    } else {
        greedy_lines(tokens, width, space, usize::MAX)
    }
}

// Indents, list markers and dropped initials only constrain the first few
// lines. Stop once their breaks are known, even in a long paragraph.
fn greedy_lines(tokens: &[Token], width: f64, space: f64, limit: usize) -> Vec<usize> {
    let mut breaks = Vec::new();
    let mut start = 0;
    let mut used = 0.;
    for (i, t) in tokens.iter().enumerate() {
        if i > start && (tokens[i - 1].forced || used + t.w > width + 0.0001) {
            let mut end = i;
            used = 0.;
            if is_citation(t)
                && let Some(index) = tokens[start..i].iter().rposition(|t| !is_citation(t))
                && index > 0
            {
                let carry = tokens[start + index..i]
                    .iter()
                    .map(|v| v.w + space)
                    .sum::<f64>();
                if carry + t.w <= width {
                    end = start + index;
                    used = carry;
                }
            }
            breaks.push(end);
            if breaks.len() == limit {
                return breaks;
            }
            start = end;
        }
        used += t.w + space;
    }
    breaks.push(tokens.len());
    breaks
}

fn optimal_breaks(tokens: &[Token], width: f64, space: f64) -> Vec<usize> {
    let mut breaks = Vec::new();
    // Minimise squared slack over the complete paragraph. Cap the search
    // window to bound work even on a page full of zero-width glyphs.
    let n = tokens.len();
    let mut costs = vec![f64::INFINITY; n + 1];
    let mut next = vec![n; n];
    costs[n] = 0.;
    for start in (0..n).rev() {
        let mut used = 0.;
        for end in start..n.min(start + 256) {
            used += tokens[end].w;
            if used > width + 0.0001 {
                break;
            }
            let mut cost = costs[end + 1]
                + if end + 1 == n {
                    0.
                } else {
                    (width - used).powi(2)
                };
            if end + 1 < n && is_citation(&tokens[end + 1]) {
                cost += width * width * 100.;
            }
            if cost < costs[start] {
                next[start] = end + 1;
                costs[start] = cost;
            }
            if tokens[end].forced {
                break;
            }
            used += space;
        }
    }
    let mut begin = 0;
    while begin < n {
        begin = next[begin];
        breaks.push(begin);
    }
    breaks
}

#[cfg(test)]
mod tests {
    use super::*;
    fn token(w: f64) -> Token<'static> {
        Token {
            w,
            ..Token::default()
        }
    }

    #[test]
    fn paragraph_search_can_trade_a_full_first_line_for_less_slack_overall() {
        // Measure 10 points, interword space 1. Greedy leaves 7 blank points
        // on line two. The better breaks leave 3 and 4 on the first two lines.
        let tokens = [3., 3., 2., 3., 7.].map(token);
        assert_eq!(boundaries(&tokens, 10., 1., false), [3, 4, 5]);
        assert_eq!(boundaries(&tokens, 10., 1., true), [2, 4, 5]);
    }

    #[test]
    fn keep_citations_with_their_word_in_both_breakers() {
        let mut tokens = [4., 4., 2.].map(token);
        tokens[2].link = Some("bib-a".into());
        assert_eq!(greedy_lines(&tokens, 10., 1., 1), [1]);
        for optimal in [false, true] {
            assert_eq!(boundaries(&tokens, 10., 1., optimal), [1, 3]);
        }
    }

    #[test]
    fn test_paragraph_greedy_lines_limited_by_dropcap() {
        let mut tokens = [1., 3., 4., 3., 6., 4.].map(token);
        tokens[0].forced = true;
        assert_eq!(greedy_lines(&tokens, 10., 1., 2), [1, 3]);
        assert_eq!(greedy_lines(&tokens, 10., 1., 3), [1, 3, 5]);
        assert_eq!(boundaries(&tokens, 10., 1., false), [1, 3, 5, 6]);
    }
}
