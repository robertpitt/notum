//! Value-only bridge. SwiftUI already subtracts the keyboard and system insets.
use crate::layout::{
    InputMethod, LayoutOptions, Mode, NavigationLayout, PaneLayout, PanelPresentation,
    ToolbarAction, UiEnvironment, WorkspaceLayout,
};

/// Keep in sync with NotumLayout in Bridge.h. All dimensions are points.
#[repr(C)]
pub struct NotumLayout {
    source_width: f32,
    source_height: f32,
    sidebar_width: f32,
    bar_height: f32,
    status_height: f32,
    header_padding: f32,
    footer_padding: f32,
    horizontal: bool,
    sidebar: bool,
    sheet: bool,
    open: bool,
    new_document: bool,
    documents: bool,
    modes: bool,
    export_pdf: bool,
    save: bool,
    editing: bool,
    reading: bool,
    formatting: bool,
    tools: bool,
    page_count: bool,
    fit: bool,
}

/// Resolve a touch workspace. The reserved chrome is the SwiftUI header,
/// document status and footer. PDFKit supplies one interactive view per document.
#[unsafe(no_mangle)]
pub extern "C" fn notum_layout(
    width: f32,
    height: f32,
    text_scale: f32,
    modes_width: f32,
    mode: u8,
    split_ratio: f32,
    documents_open: bool,
) -> NotumLayout {
    let mut env = UiEnvironment::new(width, height, InputMethod::Touch);
    let density = env.input.density();
    env.chrome.top = density.bar_height() + density.status_height();

    env.text_scale = text_scale;
    env.modes_width = Some(modes_width);
    let options = LayoutOptions {
        split_ratio,
        sidebar_width: if documents_open { 280. } else { 0. },
        minimap: false,
    };
    let mode = Mode::ALL
        .get(usize::from(mode))
        .copied()
        .unwrap_or(Mode::Read);
    if mode != Mode::Read {
        env.chrome.bottom = density.bar_height();
    }
    let plan = WorkspaceLayout::resolve(&env, &options, mode);
    let source = plan.source.unwrap_or_default();
    NotumLayout {
        source_width: source.width,
        source_height: source.height,
        sidebar_width: plan.sidebar.map_or(0., |r| r.width),
        bar_height: density.bar_height(),
        status_height: density.status_height(),
        header_padding: plan.header_padding,
        footer_padding: plan.footer.padding,
        horizontal: plan.panes == PaneLayout::SideBySide,
        sidebar: plan.navigation == NavigationLayout::Sidebar,
        sheet: plan.panels == PanelPresentation::Sheet,
        open: plan.toolbar.shows(ToolbarAction::Open),
        new_document: plan.toolbar.shows(ToolbarAction::New),
        documents: plan.toolbar.shows(ToolbarAction::Documents),
        modes: plan.toolbar.shows(ToolbarAction::Modes),
        export_pdf: plan.toolbar.shows(ToolbarAction::Export),
        save: plan.toolbar.shows(ToolbarAction::Save),
        editing: plan.footer.editing,
        reading: plan.footer.reading,
        formatting: plan.footer.formatting,
        tools: plan.footer.tools,
        page_count: plan.footer.page_count,
        fit: plan.footer.fit,
    }
}
