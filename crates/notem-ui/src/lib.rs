//! Notum's shared GPUI controls and editor presentation model.
//!
//! Build a screen by composing these elements and attaching listeners in
//! the host. The host owns layout, document state, shortcuts and file access.
//! Native and browser desktop hosts can enable the optional `kit` feature for
//! the code editor, title bar, navigation, preview dock and shortcut panel.
//!
//! ```
//! use gpui::prelude::*;
//! use notem_ui::{Mode, Density, Tone, action, bar, mode_button, segments};
//!
//! fn document_controls(active: Mode, density: Density) -> impl IntoElement {
//!     let modes = segments().children(Mode::ALL.map(|mode| mode_button(mode, active, density)));
//!     bar(density.height() + 6.).justify_between()
//!         .child(modes)
//!         .child(action("save", "Save", Tone::Primary, density))
//! }
//! ```
#![forbid(unsafe_code)]

pub mod color;
mod controls;
mod templates;

pub use controls::{
    Density, Mode, Tone, action, bar, icon_button, mode_button, row, segment, segments,
};
pub use templates::{
    ARTICLE, BLANK, DOCUMENTATION, FOLD, GRAPHICS, KITCHEN_SYNC, MARKDOWN, PAPER, TEMPLATES,
    Template,
};

mod syntax;
pub use syntax::{SyntaxStyle, highlight_style, syntax_style};

mod document;
pub use document::{Heading, Page, at_byte, export_bytes, export_bytes_in, on_page, outline};

mod icons;
pub use icons::Icon;

mod raster;
pub use raster::{bgra_image, paint_sheet, rgba_image};

#[cfg(feature = "kit")]
pub mod kit;
mod surfaces;
pub use surfaces::{
    build_status, caption, command_list, command_panel, command_row, document_name, inline_button,
    panel, panel_overlay, panel_title, rail, scrim, setting, settings_page, status_bar,
    status_message, stepper, tab, tab_strip, toolbar, workspace,
};

mod preview;
pub use preview::{PreviewFormat, minimap_band, page_highlight, paper, preview_canvas, sheet};

mod preferences;
pub use preferences::{COMPILE_DELAY, Preferences, TEXT_SIZE};

mod scroll;
pub use scroll::{Marker, ScrollCurve, markers};
