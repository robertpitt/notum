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
    Error(String),
    Cancelled,
    Back,
}

#[cfg(target_os = "android")]
pub use crate::bridge::{
    edit, export, finish, layout, open, replace, save, save_settings, set_source, settings,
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
    pub fn layout(_: bool, _: f32, _: f32, _: f32, _: f32, _: bool) {}
    pub fn set_source(_: &str) {}
    pub fn settings() -> String {
        String::new()
    }
    pub fn save_settings(_: &str) {}
    pub fn open() {}
    pub fn save(_: Option<&str>, _: &str, _: &str, _: &str) {}
    pub fn export(_: &str, _: &str, _: &[u8]) {}
    pub fn edit(_: &str, _: &str) {}
    pub fn replace(_: usize, _: usize, _: &str) {}
    pub fn finish() {}
}

#[cfg(any(target_os = "android", test))]
pub(super) mod text {
    use notum_ide::{Expansion, authoring};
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
    // byte contains font flags. The low three bytes are opaque RGB.
    pub fn colors(source: &str) -> Vec<i32> {
        let mut result = Vec::new();
        let (mut byte, mut units) = (0, 0);
        for (range, ink) in notum_syntax::highlight::runs(source) {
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
        result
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
            assert!(colors.chunks_exact(3).any(|run| run[..2] == [5, 10]));
        }
    }
}
