//! Narrow, owned interfaces to the native Notum desktop components on macOS.
#![cfg(target_os = "macos")]

mod preview;
pub use preview::{Article, Pdf};
