//! Single-window Android hosts for GPUI. The application owns the window,
//! the Android UI thread owns the surface, and only GPUI dispatches gestures.
#[cfg(any(test, target_os = "android"))]
mod input;
#[cfg(target_os = "android")]
mod platform;
#[cfg(any(test, target_os = "android"))]
mod queue;
#[cfg(target_os = "android")]
pub use platform::*;

#[cfg(test)]
mod tests;
