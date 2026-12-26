//! Continuous, demand-rendered paper. List rows know their aspect ratio before
//! pixels arrive, so a background raster never changes the scroll position.
use crate::{document::Page, preferences};
use notum_session::SourceLocation;
#[cfg(target_os = "macos")]
mod article;
mod camera;
mod dock;
mod minimap;
#[cfg(target_os = "macos")]
mod pdf;
use gpui_kit::{
    assets::IconName,
    component::{
        Sizable,
        button::{Button, ButtonVariants},
    },
    prelude::*,
    *,
};
use std::{collections::BTreeMap, sync::Arc};

const INSET: Pixels = px(10.);
const BORDER: Pixels = px(1.);
const GAP: Pixels = px(3.);

pub struct PageScroll;
pub(super) use camera::Paper;
const DOCK_SPACE: Pixels = px(52.);
pub struct ToggleRead;

impl EventEmitter<PageScroll> for Preview {}
impl EventEmitter<ToggleRead> for Preview {}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Format {
    #[default]
    Svg,
    Png,
    #[cfg(target_os = "macos")]
    Pdf,
    Html,
}
impl Format {
    #[cfg(target_os = "macos")]
    pub const ALL: [Self; 4] = [Self::Svg, Self::Png, Self::Pdf, Self::Html];
    #[cfg(not(target_os = "macos"))]
    pub const ALL: [Self; 2] = [Self::Svg, Self::Png];
    pub fn label(self) -> &'static str {
        match self {
            Self::Svg => "SVG",
            Self::Png => "PNG",
            #[cfg(target_os = "macos")]
            Self::Pdf => "PDF",
            Self::Html => "HTML",
        }
    }
}

fn bitmap(width: u32, height: u32, mut rgba: Vec<u8>) -> anyhow::Result<Arc<RenderImage>> {
    // The PNG export and Core Graphics draw RGBA on white. GPUI uses BGRA.
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    bgra_image(width, height, rgba)
}

fn bgra_image(width: u32, height: u32, bgra: Vec<u8>) -> anyhow::Result<Arc<RenderImage>> {
    let pixels = image::RgbaImage::from_raw(width, height, bgra)
        .ok_or_else(|| anyhow::anyhow!("Invalid page bitmap"))?;
    Ok(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
}

// Notum emits dimensions in points. Keep the native PNG grid for zooming,
// except for sheets larger than our texture budget.
fn png_fits(svg: &str) -> bool {
    svg.split_once("viewBox=\"0 0 ")
        .and_then(|(_, rest)| rest.split_once('"'))
        .and_then(|(dims, _)| dims.split_once(' '))
        .is_some_and(|(w, h)| {
            [w, h]
                .iter()
                .all(|n| n.parse::<f32>().is_ok_and(|v| v > 0. && v <= 3072.))
        })
}

pub struct PageClick {
    pub page: usize,
    pub x: f64,
    pub y: f64,
    pub aspect: f64,
}

impl PageClick {
    fn from_point(
        page: usize,
        scale: f32,
        item: Bounds<Pixels>,
        point: Point<Pixels>,
    ) -> Option<Self> {
        // The list's item includes the paper gutter and border. Only the
        // image inside that border corresponds to Notum's page coordinates.
        let (offset, width) = camera::horizontal(item.size.width, scale);
        let left = item.left() + offset;
        let top = item.top() + INSET + BORDER;
        let height = item.bottom() - GAP - BORDER - top;
        let x = f64::from((point.x - left) / width);
        let y = f64::from((point.y - top) / height);
        if !(0. ..=1.).contains(&x) || !(0. ..=1.).contains(&y) {
            return None;
        }
        Some(Self {
            page,
            x,
            y,
            aspect: f64::from(width / height),
        })
    }
}

impl EventEmitter<PageClick> for Preview {}

#[derive(Default)]
struct Tile {
    image: Option<Arc<RenderImage>>,
    frame: Option<notum_svg::PreviewFrame>,
    pending: Option<Task<()>>,
    failed: bool,
    stale: bool,
    resolution: u32,
}

impl Tile {
    fn current(&self) -> bool {
        self.image.is_some() && !self.stale && !self.failed
    }

    fn replace(&mut self, old: &Page, next: &Page) {
        if !Arc::ptr_eq(&old.svg, &next.svg) {
            // During a burst let the current render finish. Restarting
            // on every keystroke can starve a slow page indefinitely.
            if next.aspect != old.aspect {
                self.pending = None;
            }
            self.failed = false;
            self.stale = true;
        }
    }

    fn finish(&mut self, stale: bool, image: Option<Arc<RenderImage>>) {
        self.pending = None;
        // A superseded image can show progress but must not enable
        // navigation with a newer source map. Keep old pixels on errors.
        self.failed = image.is_none() && !stale;
        self.stale = stale || self.failed;
        if image.is_some() {
            self.image = image;
        }
    }
}

pub struct Preview {
    miniature: bool,
    lens: Option<std::ops::Range<f64>>,
    format: Format,
    menu: bool,
    obscured: bool,
    zoom: f32,
    pan: Pixels,
    drag_start: Option<Point<Pixels>>,
    dragged: bool,
    pub(super) viewport: Bounds<Pixels>,
    placeholder: &'static str,
    #[cfg(target_os = "macos")]
    article: article::Article,
    #[cfg(target_os = "macos")]
    pdf: Option<Arc<pdf::Document>>,
    list: ListState,
    pages: Vec<Page>,
    tiles: BTreeMap<usize, Tile>,
    current: usize,
    pub(super) highlight: Option<SourceLocation>,
}

#[cfg(not(target_family = "wasm"))]
impl Preview {
    /// Native smoke check of the laid-out list row after its image arrives.
    pub(super) fn measured_sheet(&self, index: usize) -> Option<Size<Pixels>> {
        let page = self.pages.get(index)?;
        let item = self.list.bounds_for_item(index)?;
        if !self.tiles.get(&index)?.current() {
            return None;
        }
        let h = item.size.height - INSET - GAP;
        let w = camera::horizontal(item.size.width, page.scale).1 + BORDER * 2.;
        assert!(
            (h - w / page.aspect).abs() < px(2.),
            "sheet {} has the wrong height",
            index + 1
        );
        Some(size(w, h))
    }

    // The native smoke check dispatches mouse events to the painted page.
    pub(super) fn highlight_center(&self) -> Option<Point<Pixels>> {
        let row = self.highlight.as_ref()?;
        let n = row.page - 1;
        let tile = self.tiles.get(&n)?;
        if !tile.current() {
            return None;
        }
        let item = self.list.bounds_for_item(n)?;
        let (left, width) = camera::horizontal(item.size.width, self.pages[n].scale);
        let height = item.size.height - INSET - GAP - BORDER * 2.;
        let target = point(
            item.left() + left + width * (row.x + row.width / 2.) as f32,
            item.top() + INSET + BORDER + height * (row.y + row.height / 2.) as f32,
        );
        self.viewport.contains(&target).then_some(target)
    }

    pub(super) fn first_page_current(&self) -> bool {
        self.tiles.get(&0).is_some_and(Tile::current)
    }

    pub(super) fn first_page_ready(&self) -> bool {
        self.tiles
            .get(&0)
            .and_then(|tile| tile.image.as_ref())
            .is_some_and(|image| {
                image.as_bytes(0).is_some_and(|bytes| {
                    bytes.as_chunks::<4>().0.iter().any(|pixel| {
                        pixel[3] > 0 && pixel[..3].iter().any(|&channel| channel < 220)
                    })
                })
            })
    }
}

impl Preview {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let list = ListState::new(0, ListAlignment::Top, px(260.));
        list.set_scroll_handler(cx.listener(|view, event: &ListScrollEvent, window, cx| {
            let first = event.visible_range.start;
            view.current = first;
            let keep = first.saturating_sub(2)..event.visible_range.end + 2;
            // Dropping a pending Task cancels offscreen work.
            view.tiles.retain(|n, _| keep.contains(n));
            // ListState is mutably borrowed during its callback, so read
            // the new anchor once GPUI has finished handling the wheel event.
            cx.defer_in(window, |view, _, cx| view.scrolled(cx));
        }));
        Self {
            miniature: false,
            lens: None,
            format: Format::Svg,
            zoom: 1.,
            pan: px(0.),
            drag_start: None,
            dragged: false,
            menu: false,
            obscured: false,
            viewport: Bounds::default(),
            placeholder: "Typesetting…",
            #[cfg(target_os = "macos")]
            article: Default::default(),
            #[cfg(target_os = "macos")]
            pdf: None,
            list,
            pages: vec![],
            tiles: BTreeMap::new(),
            current: 0,
            highlight: None,
        }
    }

    pub fn replace(&mut self, pages: Vec<Page>, cx: &mut Context<Self>) {
        self.tiles.retain(|&n, tile| {
            let Some(next) = pages.get(n) else {
                return false;
            };
            tile.replace(&self.pages[n], next);
            true
        });
        let changed = self.pages.len() != pages.len()
            || self
                .pages
                .iter()
                .zip(&pages)
                .any(|(old, new)| old.aspect != new.aspect || old.scale != new.scale);
        #[cfg(target_os = "macos")]
        if self.pdf.is_some()
            && (changed
                || self
                    .pages
                    .iter()
                    .zip(&pages)
                    .any(|(a, b)| !Arc::ptr_eq(&a.svg, &b.svg)))
        {
            self.pdf = Some(pdf::Document::new(&pages));
        }
        self.pages = pages;
        if changed {
            let mut top = self.list.logical_scroll_top();
            top.item_ix = top.item_ix.min(self.pages.len().saturating_sub(1));
            self.list.reset(self.pages.len());
            self.list.scroll_to(top);
            self.current = top.item_ix;
        }
        // A covered window may not receive another layout pass immediately.
        // Write mode requests only thumbnail resolution on its own surface.
        if !self.obscured {
            self.request_page(self.current, cx);
        }
        cx.notify();
    }

    /// Explain an empty pane. Pages from an earlier revision take precedence.
    pub fn set_placeholder(&mut self, text: &'static str, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.placeholder, text) != text {
            cx.notify();
        }
    }

    pub fn jump(&mut self, n: usize, cx: &mut Context<Self>) {
        self.highlight = None;
        self.scroll(n, px(0.), cx);
    }

    pub fn clear_highlight(&mut self, cx: &mut Context<Self>) {
        if self.highlight.take().is_some() {
            cx.notify();
        }
    }

    pub fn mark(&mut self, row: &SourceLocation, cx: &mut Context<Self>) {
        self.highlight = Some(row.clone());
        cx.notify();
    }

    pub fn reveal(&mut self, row: &SourceLocation, cx: &mut Context<Self>) {
        self.highlight = Some(row.clone());
        self.follow(row, cx);
    }

    fn scroll(&mut self, n: usize, offset: Pixels, cx: &mut Context<Self>) {
        self.current = n.min(self.pages.len().saturating_sub(1));
        self.tiles.retain(|n, _| n.abs_diff(self.current) <= 3);
        self.list.scroll_to(ListOffset {
            item_ix: self.current,
            offset_in_item: offset,
        });
        cx.notify();
    }

    #[cfg(target_os = "macos")]
    pub(super) fn toggle_format(&mut self, cx: &mut Context<Self>) {
        self.set_format(
            if self.format == Format::Svg {
                Format::Pdf
            } else {
                Format::Svg
            },
            cx,
        );
    }

    pub fn format(&self) -> Format {
        self.format
    }

    pub fn set_obscured(&mut self, obscured: bool, cx: &mut Context<Self>) {
        if self.obscured == obscured {
            return;
        }
        self.obscured = obscured;
        self.menu = false;
        #[cfg(target_os = "macos")]
        if obscured {
            self.article.detach();
        }
        cx.notify();
    }

    /// A choice made by the user, which later launches start with.
    pub fn choose_format(&mut self, format: Format, cx: &mut Context<Self>) {
        self.set_format(format, cx);
        preferences::change(cx, |p| p.format = format);
    }

    pub fn set_format(&mut self, format: Format, cx: &mut Context<Self>) {
        self.menu = false;
        if self.format != format && Format::ALL.contains(&format) {
            self.format = format;
            #[cfg(target_os = "macos")]
            {
                self.article.detach();
                self.pdf = (format == Format::Pdf).then(|| pdf::Document::new(&self.pages));
            }
            self.tiles.clear();
            self.request_page(self.current, cx);
        }
        cx.notify();
    }

    fn request_page(&mut self, n: usize, cx: &mut Context<Self>) {
        let Some(page) = self.pages.get(n) else {
            return;
        };
        if self.format == Format::Html {
            return;
        }
        let png = self.format == Format::Png;
        let resolution = if self.miniature {
            256
        } else if png {
            3072
        } else {
            512 * (3. * self.zoom.clamp(1., 2.)).ceil() as u32
        };
        let tile = self.tiles.entry(n).or_default();
        if tile.resolution != resolution {
            tile.resolution = resolution;
            tile.pending = None;
            tile.stale = true;
            tile.failed = false;
        }
        if tile.pending.is_none() && (tile.image.is_none() || tile.stale) && !tile.failed {
            let svg = page.svg.clone();
            let requested = svg.clone();
            let previous = tile.frame.take().zip(tile.image.clone());
            let renderer = cx.svg_renderer();
            // Bound GPU allocations even for unusual manuscript dimensions.
            let width = (resolution as f32).min(4096. * page.aspect).max(1.);
            let height = (width / page.aspect).clamp(1., 4096.);
            let size = size(
                DevicePixels(width.round() as i32),
                DevicePixels(height.round() as i32),
            );
            #[cfg(target_os = "macos")]
            let pdf = self.pdf.clone();
            let task = cx.background_spawn(async move {
                #[cfg(target_os = "macos")]
                if let Some(doc) = pdf {
                    return doc
                        .render(n, size.width.0 as u32, size.height.0 as u32)
                        .map(|image| (image, None));
                }
                if png && png_fits(&svg) {
                    let pixels =
                        notum_svg::render(svg.as_bytes()).map_err(|e| anyhow::anyhow!("{e}"))?;
                    return bitmap(pixels.width(), pixels.height(), pixels.take())
                        .map(|image| (image, None));
                }
                let width = size.width.0 as u32;
                let height = size.height.0 as u32;
                let previous = previous
                    .as_ref()
                    .and_then(|(frame, image)| Some((frame, image.as_bytes(0)?)));
                if let Some((frame, bytes)) =
                    notum_svg::PreviewFrame::render_bgra(&svg, width, height, previous)
                {
                    return bgra_image(width, height, bytes).map(|image| (image, Some(frame)));
                }
                let parsed = renderer.parse_svg(svg.as_bytes())?;
                let image = renderer.render_parsed(&parsed, SvgSize::ExactSize(size))?;
                Ok::<_, anyhow::Error>((image, None))
            });
            tile.pending = Some(cx.spawn(async move |this, cx| {
                let result = task.await;
                let _ = this.update(cx, |view, cx| {
                    if let Some(tile) = view.tiles.get_mut(&n) {
                        let stale = !Arc::ptr_eq(&view.pages[n].svg, &requested);
                        let (image, frame) = result.ok().unzip();
                        tile.frame = frame.flatten();
                        tile.finish(stale, image);
                        if stale && !view.obscured {
                            view.request_page(n, cx);
                        }
                        cx.notify();
                    }
                });
            }));
        }
    }

    fn page(&mut self, n: usize, cx: &mut Context<Self>) -> AnyElement {
        self.request_page(n, cx);
        let Some(page) = self.pages.get(n) else {
            return div().into_any_element();
        };
        let tile = &self.tiles[&n];
        let ready = tile.current();
        let highlight = self
            .highlight
            .as_ref()
            .filter(|row| ready && row.page == n + 1);
        div()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .px(INSET)
            .pt(INSET)
            .pb(GAP)
            .on_scroll(cx.listener(|view, event: &ScrollEvent, window, cx| {
                // Consume Shift-wheel here, before the list can also scroll vertically.
                if event.modifiers.shift && view.zoom > 1. {
                    view.wheel(event, window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .id(("paper", n))
                    .relative()
                    .w(relative(page.scale))
                    .min_w(BORDER * 2. + px(1.))
                    .min_h(BORDER * 2. + px(1.))
                    .aspect_ratio(page.aspect)
                    .bg(rgb(0xffffff))
                    .shadow_sm()
                    .border(BORDER)
                    .border_color(rgb(0xd2d2dd))
                    .overflow_hidden()
                    .when_some(tile.image.as_ref(), |this, image| {
                        this.child(img(image.clone()).size_full())
                    })
                    .when_some(
                        self.lens.as_ref().and_then(|area| minimap::band(area, n)),
                        |el, band| {
                            el.child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .top(relative(band.start))
                                    .h(relative(band.end - band.start))
                                    .bg(rgba(0x7954da24))
                                    .border_l_2()
                                    .border_color(rgb(0x7350cf)),
                            )
                        },
                    )
                    .when_some(highlight, |this, row| {
                        this.child(
                            div()
                                .absolute()
                                .left(relative(row.x as f32))
                                .top(relative(row.y as f32))
                                .w(relative(row.width as f32))
                                .h(relative(row.height as f32))
                                .rounded_sm()
                                .border_1()
                                .border_color(rgba(0x7045d690))
                                .bg(rgba(0x764ee32b)),
                        )
                    })
                    .when(ready, |this| {
                        this.cursor_pointer().on_click(cx.listener(
                            move |view, event: &ClickEvent, _, cx| {
                                if !view.dragged
                                    && view.tiles.get(&n).is_some_and(Tile::current)
                                    && let Some(item) = view.list.bounds_for_item(n)
                                    && let Some(hit) = PageClick::from_point(
                                        n + 1,
                                        view.pages[n].scale,
                                        item,
                                        event.position(),
                                    )
                                {
                                    cx.emit(hit);
                                }
                            },
                        ))
                    })
                    .when(tile.failed, |this| {
                        this.p_4()
                            .text_color(rgb(0xaa3333))
                            .child("Could not draw page")
                    }),
            )
            .into_any_element()
    }
}

impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let measure = cx.weak_entity();
        let mut pane = div()
            .relative()
            .size_full()
            .bg(rgb(if self.miniature { 0xf2f2f8 } else { 0xe3e4ec }))
            .overflow_hidden()
            .flex()
            .justify_center()
            .child(
                canvas(
                    move |bounds, _, cx| {
                        let _ = measure.update(cx, |view, cx| view.resize(bounds, cx));
                    },
                    |_, _, _, _| (),
                )
                .absolute()
                .inset_0(),
            );
        if self.pages.is_empty() {
            return pane
                .items_center()
                .text_sm()
                .text_color(rgb(0x636379))
                .child(if self.miniature {
                    "…"
                } else {
                    self.placeholder
                });
        }
        if self.format == Format::Html {
            #[cfg(target_os = "macos")]
            {
                pane = pane.child(self.article(cx));
            }
        } else {
            let view = cx.weak_entity();
            let paper = list(self.list.clone(), move |n, _, cx| {
                view.update(cx, |this, cx| this.page(n, cx))
                    .unwrap_or_else(|_| div().into_any_element())
            })
            .absolute()
            .top_0()
            .left(self.left())
            .w(relative(self.zoom))
            .h_full()
            .pb(if self.miniature { GAP } else { DOCK_SPACE });
            if self.miniature {
                return pane.child(paper);
            }
            pane = pane
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|view, event: &MouseDownEvent, _, _| {
                        view.dragged = false;
                        view.drag_start = (view.zoom > 1.).then_some(event.position);
                    }),
                )
                .on_mouse_move(cx.listener(Self::drag))
                .on_scroll(cx.listener(Self::wheel))
                .on_pinch(cx.listener(|this, gesture: &PinchEvent, _, cx| {
                    this.zoom_at(this.zoom * (1. + gesture.delta), gesture.position, cx);
                    cx.stop_propagation();
                }))
                .child(paper);
        }
        pane.child(self.controls(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{Page, PageClick, Tile, bitmap};
    use gpui_kit::{Bounds, Task, point, px, size};
    use std::sync::Arc;

    #[test]
    fn superseded_renders_show_progress_without_enabling_navigation() {
        let old = Page {
            svg: Arc::new("one".into()),
            aspect: 0.75,
            width_pt: 600.,
            scale: 1.,
        };
        let next = Page {
            svg: Arc::new("two".into()),
            ..old.clone()
        };
        let mut tile = Tile {
            pending: Some(Task::ready(())),
            ..Default::default()
        };
        tile.replace(&old, &next);
        assert!(tile.pending.is_some());
        let image = bitmap(1, 1, vec![255; 4]).unwrap();
        tile.finish(true, Some(image.clone()));
        assert!(tile.pending.is_none() && tile.image.is_some() && !tile.current());
        tile.finish(true, None);
        assert!(!tile.failed && tile.image.is_some());
        tile.finish(false, Some(image));
        assert!(tile.current());
        tile.pending = Some(Task::ready(()));
        tile.replace(&next, &Page { aspect: 1., ..old });
        assert!(tile.pending.is_none() && !tile.current());
        tile.finish(false, None);
        assert!(tile.failed && tile.image.is_some());
    }

    #[test]
    fn intrinsic_png_pixels_obey_the_texture_budget_and_gpui_channel_order() {
        assert!(super::png_fits(
            r#"<svg width="595pt" height="842pt" viewBox="0 0 595 842">"#
        ));
        assert!(!super::png_fits(r#"<svg viewBox="0 0 3100 840">"#));
        let image = super::bitmap(1, 1, vec![31, 125, 204, 255]).unwrap();
        assert_eq!(image.as_bytes(0).unwrap(), &[204, 125, 31, 255]);
    }

    #[test]
    fn page_click_removes_border_and_gutter_after_scrolling() {
        let item = Bounds::new(point(px(610.), px(-200.)), size(px(622.), px(815.)));
        let hit = PageClick::from_point(7, 1., item, point(px(771.), px(211.))).unwrap();
        assert_eq!(hit.page, 7);
        assert_eq!((hit.x, hit.y, hit.aspect), (0.25, 0.5, 0.75));
        assert!(PageClick::from_point(7, 1., item, point(px(615.), px(8.))).is_none());
        assert!(PageClick::from_point(7, 1., item, point(px(710.), px(614.))).is_none());
        assert!(PageClick::from_point(7, 0.5, item, point(px(740.), px(8.))).is_none());
        let hit = PageClick::from_point(7, 0.5, item, point(px(921.), px(211.))).unwrap();
        assert_eq!((hit.x, hit.y), (0.5, 0.5));
    }
}
