//! Re-evaluate the current viewport after each completed job. Queueing a job
//! per list row makes a fling spend seconds drawing pages already passed.
use super::*;
use std::{ops::Range, time::Duration};
use web_time::Instant;

pub(super) const DRAFT: u32 = 512;
const SETTLE: Duration = Duration::from_millis(120);
const MIB: usize = 1024 * 1024;

#[derive(Default)]
pub(super) struct Motion {
    last: Option<(ListOffset, Instant)>,
    backwards: bool,
    settle: Option<Task<()>>,
}

impl Motion {
    fn moved(&mut self, top: ListOffset, now: Instant) -> bool {
        let (old, time) = self.last.replace((top, now)).unwrap_or((
            ListOffset {
                item_ix: 0,
                offset_in_item: px(0.),
            },
            now,
        ));
        let delta = top.offset_in_item - old.offset_in_item;
        if top.item_ix == old.item_ix && delta == px(0.) {
            return false;
        }
        self.backwards =
            top.item_ix < old.item_ix || (top.item_ix == old.item_ix && delta < px(0.));
        let elapsed = now.duration_since(time).as_secs_f32().clamp(0.016, 0.06);
        self.settle.is_some() || top.item_ix != old.item_ix || delta.abs() > px(elapsed * 1800.)
    }
}

fn ahead(range: Range<usize>, count: usize, backwards: bool) -> impl Iterator<Item = usize> {
    (0..8).filter_map(move |i| {
        if backwards {
            range.start.checked_sub(i + 1)
        } else {
            (range.end + i < count).then_some(range.end + i)
        }
    })
}

impl Tile {
    fn cost(&self) -> usize {
        self.image
            .as_ref()
            .and_then(|i| i.as_bytes(0))
            .map_or(0, <[u8]>::len)
    }

    fn needs(&self, resolution: u32) -> bool {
        self.pending.is_none()
            && (!self.failed || self.resolution != resolution)
            && (!self.current() || (resolution != DRAFT && self.resolution != resolution))
    }
}

// Budget the actual BGRA allocations, independent of sheet size or zoom.
// Visible pages and active jobs are pinned until the viewport moves.
fn trim(tiles: &mut BTreeMap<usize, Tile>, visible: &Range<usize>, budget: usize) -> usize {
    let mut used: usize = tiles.values().map(Tile::cost).sum();
    while used > budget {
        let victim = tiles
            .iter()
            .filter(|(n, tile)| !visible.contains(n) && tile.pending.is_none())
            .min_by_key(|(_, tile)| tile.last_used)
            .map(|(&n, _)| n);
        let Some(n) = victim else { break };
        used -= tiles.remove(&n).unwrap().cost();
    }
    used
}

impl Preview {
    pub(super) fn track_motion(&mut self, top: ListOffset, cx: &mut Context<Self>) {
        if self.miniature || !self.motion.moved(top, Instant::now()) {
            return;
        }
        let delay = cx.background_executor().timer(SETTLE);
        self.motion.settle = Some(cx.spawn(async move |this, cx| {
            delay.await;
            let _ = this.update(cx, |view, cx| {
                view.motion.settle = None;
                view.schedule(cx);
            });
        }));
    }

    pub(super) fn visible(&self) -> Range<usize> {
        let Some(viewport) = self.paper_size() else {
            return self.current..(self.current + 1).min(self.pages.len());
        };
        let mut top = self.list.logical_scroll_top();
        let start = top.item_ix.min(self.pages.len() - 1);
        top.offset_in_item += viewport.height;
        let bottom = camera::normalize(top, &self.pages, viewport.width);
        start..bottom.item_ix + 1
    }

    pub(super) fn schedule(&mut self, cx: &mut Context<Self>) {
        if self.obscured || self.format == Format::Html || self.pages.is_empty() {
            return;
        }
        let visible = self.visible();
        self.tick += 1;
        for (_, tile) in self.tiles.range_mut(visible.clone()) {
            tile.last_used = self.tick;
        }
        let budget = if self.miniature { 12 * MIB } else { 128 * MIB };
        trim(&mut self.tiles, &visible, budget);
        let limit: usize = if cfg!(target_family = "wasm") { 1 } else { 2 };
        let pending = self.tiles.values().filter(|t| t.pending.is_some()).count();
        let mut slots = limit.saturating_sub(pending);
        if slots == 0 {
            return;
        }
        let resolution = if self.miniature {
            256
        } else if self.motion.settle.is_some() {
            DRAFT
        } else if self.format == Format::Png {
            3072
        } else {
            512 * (3. * self.zoom.clamp(1., 2.)).ceil() as u32
        };
        // A page about to leave the viewport is less useful than the one
        // entering it. At rest fill from the top down as usual.
        for i in 0..visible.len() {
            let n = if self.motion.settle.is_some() && !self.motion.backwards {
                visible.end - 1 - i
            } else {
                visible.start + i
            };
            if self.tiles.get(&n).is_none_or(|t| t.needs(resolution)) {
                self.request_page(n, resolution, cx);
                slots -= 1;
                if slots == 0 {
                    return;
                }
            }
        }
        if self.miniature || pending != 0 || slots != limit {
            return;
        }
        // Reserve space even after a long scroll fills the cache. Protect
        // nearer pages so warming a distant one never evicts the next one.
        for n in ahead(visible.clone(), self.pages.len(), self.motion.backwards) {
            if self.tiles.get(&n).is_none_or(|t| t.needs(DRAFT)) {
                let protected = visible.start.min(n)..visible.end.max(n + 1);
                let (w, h) = raster::dimensions(DRAFT, self.pages[n].aspect);
                let remaining = budget - (w * h * 4) as usize;
                if trim(&mut self.tiles, &protected, remaining) <= remaining {
                    self.request_page(n, DRAFT, cx);
                }
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        BTreeMap, DRAFT, Duration, Instant, ListOffset, Motion, Task, Tile, ahead, bgra_image, px,
        trim,
    };

    fn tile(width: u32, last_used: u64) -> Tile {
        Tile {
            image: Some(bgra_image(width, 1, vec![255; width as usize * 4]).unwrap()),
            last_used,
            resolution: 1536,
            ..Default::default()
        }
    }

    #[test]
    fn byte_budget_evicts_oldest_offscreen_pages_and_pins_active_jobs() {
        let mut tiles = BTreeMap::from([
            (0, tile(3, 0)),
            (1, tile(4, 2)),
            (2, tile(1, 3)),
            (3, tile(2, 1)),
        ]);
        tiles.get_mut(&3).unwrap().pending = Some(Task::ready(()));
        assert_eq!(trim(&mut tiles, &(0..1), 24), 24);
        assert_eq!(tiles.keys().copied().collect::<Vec<_>>(), [0, 2, 3]);
        assert_eq!(trim(&mut tiles, &(0..1), 0), 20);
        assert_eq!(trim(&mut tiles, &(1..2), 0), 8);
    }

    #[test]
    fn drafts_upgrade_at_rest_without_replacing_sharp_pages_in_motion() {
        let mut tile = tile(1, 0);
        assert!(!tile.needs(DRAFT));
        assert!(!tile.needs(1536));
        assert!(tile.needs(2560));
        tile.resolution = DRAFT;
        assert!(tile.needs(1536));
        assert!(!tile.needs(DRAFT));
        tile.stale = true;
        assert!(tile.needs(DRAFT));
        tile.pending = Some(Task::ready(()));
        assert!(!tile.needs(1536));
    }

    #[test]
    fn direction_reverses_at_page_boundaries_and_prefetch_stops_at_ends() {
        let mut motion = Motion::default();
        let now = Instant::now();
        let top = |item_ix, y| ListOffset {
            item_ix,
            offset_in_item: px(y),
        };
        assert!(!motion.moved(top(0, 4.), now));
        assert!(motion.moved(top(0, 500.), now + Duration::from_millis(16)));
        assert!(motion.moved(top(1, 2.), now + Duration::from_millis(32)));
        assert_eq!(ahead(1..3, 5, motion.backwards).collect::<Vec<_>>(), [3, 4]);
        assert!(motion.moved(top(0, 410.), now + Duration::from_millis(48)));
        assert_eq!(ahead(2..4, 5, motion.backwards).collect::<Vec<_>>(), [1, 0]);
        assert!(ahead(0..1, 5, motion.backwards).next().is_none());
    }
}
