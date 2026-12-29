//! One GPUI window owns the document. Java owns the text input connection
//! and Android's URI permissions. Editor notifications use UTF-16 offsets.

use crate::Viewer;
use gpui::Context;

#[derive(Debug)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub enum Event {
    Changed(crate::edit::Change),
    Cursor {
        revision: i64,
        offset: i32,
    },
    Scroll(f64),
    Filter(String),
    Shortcut(String),
    Opened {
        uri: String,
        name: String,
        source: String,
    },
    Saved {
        uri: String,
        name: String,
    },
    Exported(String),
    Publication(crate::document::Publication),
    Shared(String),
    Unchanged {
        id: i64,
        uri: String,
    },
    External {
        id: i64,
        uri: String,
        source: Option<String>,
    },
    Resume,
    Checkpoint,
    RecoveryError(String),
    TextScale(f32),
    Hinge(Option<[f32; 4]>),
    Accessibility(bool, bool),
    AccessibleAction(String),
    Error(String),
    Cancelled,
    Back,
}

#[cfg(target_os = "android")]
pub use crate::bridge::{
    check_external, edit, edit_member, export, finish, forget, layout, open, open_project,
    project_path, publication, recovery_path, replace, save, save_settings, set_source, settings,
};

#[cfg(target_os = "android")]
type Envelope = (i32, Event);

#[cfg(target_os = "android")]
fn events() -> &'static (
    async_channel::Sender<Envelope>,
    async_channel::Receiver<Envelope>,
) {
    use std::sync::OnceLock;
    static EVENTS: OnceLock<(
        async_channel::Sender<Envelope>,
        async_channel::Receiver<Envelope>,
    )> = OnceLock::new();
    EVENTS.get_or_init(async_channel::unbounded)
}

#[cfg(target_os = "android")]
static BUFFER: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

#[cfg(target_os = "android")]
pub(super) fn next_buffer() -> i32 {
    BUFFER
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        .wrapping_add(1)
}

#[cfg(target_os = "android")]
pub(super) fn send(buffer: i32, event: Event) {
    // The Android UI thread must never wait on GPUI while it detaches a surface.
    let _ = events().0.try_send((buffer, event));
}

#[cfg(target_os = "android")]
pub fn listen(cx: &mut Context<Viewer>) {
    cx.spawn(async move |this, cx| {
        while let Ok((buffer, event)) = events().1.recv().await {
            // Late IME or scroll notifications from an outgoing tab must never
            // overwrite the new one. File results and commands use buffer zero.
            if buffer != 0 && buffer != BUFFER.load(std::sync::atomic::Ordering::Relaxed) {
                continue;
            }
            if this
                .update(cx, |view, cx| {
                    view.host_event(event, cx);
                    cx.notify();
                })
                .is_err()
            {
                break;
            }
        }
    })
    .detach();
}

// The app is a cdylib on Android. Unit tests also build its model on the host.
#[cfg(not(target_os = "android"))]
pub use test_host::*;

#[cfg(not(target_os = "android"))]
mod test_host {
    use super::*;

    pub fn listen(_: &mut Context<Viewer>) {}
    pub fn layout(_: Option<notem_ui::LayoutRect>, _: f32, _: f32, _: bool) {}
    pub fn set_source(_: &str, _: i64, _: usize) {}
    pub fn recovery_path() -> Option<std::path::PathBuf> {
        None
    }
    pub fn project_path(_: &str) -> Option<std::path::PathBuf> {
        None
    }
    pub fn check_external(_: i64, _: &str, _: &str) {}
    pub fn forget(_: i64) {}
    pub fn settings() -> String {
        String::new()
    }
    pub fn save_settings(_: &str) {}
    pub fn open() {}
    pub fn open_project() {}
    pub fn edit_member(_: &[u8]) {}
    pub fn publication(_: &str, _: &str) {}
    pub fn save(_: Option<&str>, _: &str, _: &str, _: &str) {}
    pub fn export(_: &str, _: &str, _: &[u8], _: bool) {}
    pub fn edit(_: &str, _: &str) {}
    pub fn replace(_: usize, _: usize, _: &str) {}
    pub fn finish() {}
}

#[cfg(any(target_os = "android", test))]
pub(super) mod text {
    use notum_diagnostics::FileId;
    use notum_ide::{Expansion, authoring};
    use notum_syntax::{TokenKind, Tree, highlight, parse};
    use std::ops::Range;

    /// Android positions count UTF-16 code units. Round malformed offsets
    /// inside a surrogate pair down to the start of that character.
    pub fn byte_at(source: &str, offset: i32) -> usize {
        let mut left = offset.max(0) as usize;
        for (byte, c) in source.char_indices() {
            if left < c.len_utf16() {
                return byte;
            }
            left -= c.len_utf16();
        }
        source.len()
    }

    pub fn units_at(source: &str, byte: usize) -> i32 {
        source[..source.floor_char_boundary(byte.min(source.len()))]
            .encode_utf16()
            .count() as i32
    }

    // Flat triples are cheap to hand to Android in one JNI call. The high
    // byte contains font flags. The low three bytes are opaque RGB. A -1
    // style at the end of the array marks a pair of inclusive fold rows.
    pub fn colors(source: &str) -> Vec<i32> {
        let mut result = Vec::new();
        let tree = parse(FileId(0), source);
        let (mut byte, mut units) = (0, 0);
        for (range, ink) in highlight::runs_for(source, &tree) {
            let style = notem_ui::syntax_style(ink);
            units += source[byte..range.start].encode_utf16().count() as i32;
            // A heading can itself contain italic or bold markup. Advance
            // between starts, allowing overlapping style ranges.
            byte = range.start;
            let end = units + source[range].encode_utf16().count() as i32;
            result.extend([
                units,
                end,
                style.rgb as i32 | (style.bold as i32) << 24 | (style.italic as i32) << 25,
            ]);
        }
        for (first, last) in folds(source, &tree) {
            result.extend([first as i32, last as i32, -1]);
        }
        result
    }

    // Match desktop folding. Keep the opening line and any unrelated
    // content after a closing delimiter visible.
    fn folds(source: &str, tree: &Tree) -> Vec<(usize, usize)> {
        let breaks: Vec<_> = source.match_indices('\n').map(|(at, _)| at).collect();
        let row = |at| breaks.partition_point(|&line| line < at);
        let spans = tree.commands.iter().map(|c| &c.span).chain(
            tree.tokens
                .iter()
                .filter(|t| t.kind == TokenKind::FencedCode)
                .map(|t| &t.span),
        );
        let mut ranges = Vec::new();
        for span in spans {
            let first = row(span.start);
            let mut last = row(span.end);
            if last <= first {
                continue;
            }
            let stop = breaks.get(last).copied().unwrap_or(source.len());
            let tail = source[span.end..stop].trim();
            if !tail.is_empty() && !tail.starts_with("//") {
                last -= 1;
            }
            if first < last {
                ranges.push((first, last));
            }
        }
        ranges.sort_unstable_by_key(|&(first, last)| (first, std::cmp::Reverse(last)));
        ranges.dedup_by_key(|range| range.0);
        ranges
    }

    /// The first pair is the original replacement range. Remaining pairs
    /// are absolute selection stops in the new text, in Tab order.
    pub fn expand(
        source: &str,
        start: i32,
        end: i32,
        action: &str,
        arg: &str,
    ) -> Option<(String, Vec<i32>)> {
        let selection = byte_at(source, start)..byte_at(source, end);
        let (range, expansion) = match action {
            "wrap" => authoring::toggle(source, selection, arg)?,
            "snippet" => {
                let (_, template, placement) = authoring::TEXT
                    .iter()
                    .chain(authoring::BLOCKS)
                    .nth(arg.parse().ok()?)?;
                authoring::snippet(source, selection, template, *placement)
            }
            _ => return None,
        };
        Some(as_edit(source, range, expansion))
    }

    fn as_edit(source: &str, range: Range<usize>, expansion: Expansion) -> (String, Vec<i32>) {
        let start = units_at(source, range.start);
        let mut offsets = vec![start, units_at(source, range.end)];
        for stop in expansion.stops {
            offsets.push(start + units_at(&expansion.text, stop.start));
            offsets.push(start + units_at(&expansion.text, stop.end));
        }
        (expansion.text, offsets)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn utf16_offsets_do_not_split_surrogate_pairs_or_utf8_sequences() {
            let source = "⭐😀λ";
            for (index, expected) in [0, 3, 3, 7, 9, 9].into_iter().enumerate() {
                assert_eq!(byte_at(source, index as i32), expected);
            }
            assert_eq!(units_at(source, 5), 1);
            assert_eq!(units_at(source, 7), 3);
            assert_eq!(units_at(source, 12), 4);
        }

        #[test]
        fn android_selection_uses_the_same_toggles_and_stops_as_desktop() {
            let (text, ranges) = expand("😀é", 2, 3, "wrap", "**").unwrap();
            assert_eq!(text, "**é**");
            assert_eq!(ranges, [2, 3, 4, 5, 7, 7]);
            let (text, ranges) = expand("😀é", 2, 3, "snippet", "0").unwrap();
            assert!(text.contains("{ é }"));
            assert_eq!(&ranges[..2], &[2, 3]);
            assert_eq!(
                &text[(ranges[2] - 2) as usize..(ranges[3] - 2) as usize],
                "https://example.org"
            );
        }

        #[test]
        fn syntax_runs_follow_utf16_even_after_multibyte_source() {
            assert!(!colors("# **Heading** with *emphasis*").is_empty());
            let colors = colors("😀\n# Hello");
            assert!(
                colors
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .any(|run| run[..2] == [5, 10])
            );
        }

        #[test]
        fn folding_rows_keep_unrelated_text_visible_and_leave_colours_unchanged() {
            let source = "# 😃\r\n@title {\r\n  Café\r\n} after\n\n```rust\nlet a = 2;\n```";
            let tree = parse(FileId(0), source);
            assert_eq!(folds(source, &tree), [(1, 2), (5, 7)]);
            assert_eq!(highlight::runs(source), highlight::runs_for(source, &tree));
            assert!(colors(source).ends_with(&[1, 2, -1, 5, 7, -1]));
        }
    }
}
