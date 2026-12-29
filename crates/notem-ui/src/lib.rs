//! Notum's shared GPUI controls and editor presentation model.
//!
//! Build a screen by composing these elements and attaching listeners in
//! the host. Use [WorkspaceLayout] for adaptive placement. The host owns
//! document state, shortcuts and file access.
//! Native and browser desktop hosts can enable the optional `kit` feature for
//! the code editor, title bar, navigation, preview dock and shortcut panel.
//!
//! ```
//! use gpui::prelude::*;
//! use notem_ui::{Mode, Density, Tone, action, bar, mode_button};
//!
//! fn document_controls(active: Mode, density: Density) -> impl IntoElement {
//!     let modes = gpui::div().flex().children(Mode::ALL.map(|mode| mode_button(mode, active, density)));
//!     bar(density.height() + 6.).justify_between()
//!         .child(modes)
//!         .child(action("save", "Save", Tone::Primary, density))
//! }
//! ```
#![forbid(unsafe_code)]

pub mod color;
mod layout;
pub use layout::{
    DOCK_CLEARANCE, DOCK_INSET, Density, FooterLayout, InputMethod, Insets, LayoutOptions,
    LayoutRect, Mode, NavigationLayout, PaneLayout, PanelPresentation, ToolbarAction,
    ToolbarLayout, UiEnvironment, WorkspaceLayout,
};

mod controls;
mod templates;

pub use controls::{Tone, action, bar, icon_button, metrics, mode_button, row, segment, segments};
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
    EditingAction, TouchHeader, build_status, caption, command_list, command_panel, command_row,
    document_name, document_title, inline_button, mode_strip, panel, panel_overlay, panel_title,
    rail, scrim, setting, settings_page, status_bar, status_message, stepper, tab, tab_strip,
    toolbar, workspace, workspace_footer, workspace_header, workspace_status,
};

mod reader;
pub use reader::{PageControls, ReadingAction};

mod preview;
pub use preview::{PreviewFormat, minimap_band, page_highlight, paper, preview_canvas, sheet};

mod preferences;
pub use preferences::{COMPILE_DELAY, Preferences, TEXT_SIZE};

mod scroll;
pub use scroll::{Marker, ScrollCurve, markers};
