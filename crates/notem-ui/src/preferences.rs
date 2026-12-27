//! The settings schema shared by the desktop, browser and mobile editors.
use crate::PreviewFormat as Format;
use serde_json::{Map, Value, json};
use std::ops::RangeInclusive;

pub const TEXT_SIZE: RangeInclusive<f32> = 10.0..=30.0;
pub const COMPILE_DELAY: RangeInclusive<u64> = 0..=1000;

/// Editor preferences. Each host chooses how to persist changes and apply
/// settings to the current document.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preferences {
    pub font_size: f32,
    pub word_count: bool,
    pub hover_help: bool,
    pub linked_scroll: bool,
    pub compile_delay: u64,
    pub format: Format,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            font_size: 14.,
            word_count: true,
            hover_help: true,
            linked_scroll: false,
            compile_delay: 0,
            format: Format::default(),
        }
    }
}

impl Preferences {
    /// Invalid entries fall back independently. The host supplies the
    /// formats for which it has a preview renderer in preference order.
    #[must_use]
    pub fn parse(data: &Map<String, Value>, formats: &[Format]) -> Self {
        let base = Self::default();
        let flag = |key: &str, or| data.get(key).and_then(Value::as_bool).unwrap_or(or);
        Self {
            font_size: data
                .get("textSize")
                .and_then(Value::as_f64)
                .map_or(base.font_size, |n| {
                    (n.round() as f32).clamp(*TEXT_SIZE.start(), *TEXT_SIZE.end())
                }),
            word_count: flag("wordCount", base.word_count),
            hover_help: flag("hoverDocumentation", base.hover_help),
            linked_scroll: flag("linkedScrolling", base.linked_scroll),
            compile_delay: data
                .get("previewDelay")
                .and_then(Value::as_u64)
                .map_or(base.compile_delay, |n| {
                    n.clamp(*COMPILE_DELAY.start(), *COMPILE_DELAY.end())
                }),
            format: data
                .get("outputFormat")
                .and_then(Value::as_str)
                .and_then(|name| formats.iter().copied().find(|f| f.label() == name))
                .or_else(|| formats.first().copied())
                .unwrap_or(base.format),
        }
    }

    /// Stable names and values for updating just the keys changed by the user.
    #[must_use]
    pub fn entries(&self) -> [(&'static str, Value); 6] {
        [
            ("textSize", json!(self.font_size as u32)),
            ("wordCount", json!(self.word_count)),
            ("hoverDocumentation", json!(self.hover_help)),
            ("linkedScrolling", json!(self.linked_scroll)),
            ("previewDelay", json!(self.compile_delay)),
            ("outputFormat", json!(self.format.label())),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_only_formats_supported_by_the_current_host() {
        let saved = Preferences {
            format: Format::Pdf,
            linked_scroll: true,
            compile_delay: 250,
            ..Default::default()
        };
        let data = saved
            .entries()
            .map(|(key, value)| (key.to_owned(), value))
            .into_iter()
            .collect();
        assert_eq!(
            Preferences::parse(&data, &[Format::Svg, Format::Pdf]),
            saved
        );
        assert_eq!(
            Preferences::parse(&data, &[Format::Svg, Format::Png]),
            Preferences {
                format: Format::Svg,
                ..saved
            }
        );
    }
}
