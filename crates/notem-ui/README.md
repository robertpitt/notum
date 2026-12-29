# Notum UI

`notem-ui` defines GPUI components, presentation data and editor settings for Notum. Hosts can request a shared layout plan and bind their own input, commands and storage.

| Layer | What it provides |
| --- | --- |
| Core controls | Semantic colours, vector icons, compact and touch targets, text and icon actions, mode switches, menu rows |
| Responsive layout | Window measurements, input density, pane rectangles, navigation, panels and header overflow |
| Workspace | Toolbar, tabs, document title, rail, side panels, command surface, settings controls, status and diagnostics |
| Document | Templates, source styles, page geometry, source mapping, outline, sheet rendering, export encoding |
| Optional `kit` feature | GPUI Kit editor, title bar, filter, navigation rows, preview dock, shortcut panel |

## Responsive workspace

The [layout resolver](src/layout/mod.rs) uses logical pixels from the top left
of the viewport. Recompute the plan on resize, rotation, keyboard or input
changes. Keep the requested mode, sidebar width, split ratio and document state
in the host so a temporary change in available space is reversible.

```rust
use notem_ui::{InputMethod, LayoutOptions, Mode, UiEnvironment, WorkspaceLayout, metrics};

let mut env = UiEnvironment::new(390., 844., InputMethod::Touch);
let density = env.input.density();
env.chrome.top = metrics::TOUCH_HEADER;
env.chrome.bottom = density.bar_height();
env.keyboard_height = 300.;
let options = LayoutOptions::default();
let plan = WorkspaceLayout::resolve(&env, &options, Mode::Split);
assert_eq!(plan.source.unwrap().y, 96.);
assert_eq!(plan.preview.unwrap().height, 197.);
```

Supply only exclusions still present in the measured viewport. The bottom
safe area overlaps a docked keyboard. The larger of those two insets applies,
then `chrome` reserves additional space around the panes. Negative or nonfinite
lengths count as zero. Skip drawing rectangles with zero area.

| Decision | Default policy at text scale 1 |
| --- | --- |
| Density | Pointer and keyboard use 28 px targets. Touch and hybrid use 48 px. |
| Split | Stack below 600 px and use columns from 600 px. Below 192 px of height, prefer columns if two 240 px panes fit. Clamp the ratio to preserve 240 px columns or 96 px rows where possible. |
| Navigation | Offer a sidebar from 1024 px if it leaves at least 600 px. A zero requested width means closed. A drawer overlays the body. |
| Panels and minimap | Use sheets below 600 px and dialogs otherwise. Write mode can reserve a minimap from 600 px. Set `options.minimap = false` for unsupported formats. |
| Folds | A hinge spanning the body takes precedence over the ratio when both panes fit. Otherwise use the larger contiguous region. Partial cutouts belong in the safe area. |

Larger text scales increase the width and height thresholds. A scale below one
keeps the base thresholds. `panel_region` and `toolbar_region` locate the
contiguous regions available to those surfaces. Hosts supply their final heights.

### Composing a header

Use `plan.density` for square icon buttons. Set `env.toolbar_reserved` to the
extra space needed for custom controls and gaps. The resolver already
reserves the two outer margins in `plan.header_padding`. Pass the
renderer's measured mode switch width in `env.modes_width` for translated or
scaled labels. The fallback estimates 40 px per label before scaling and adds
the track and segment padding.

Use `plan.toolbar.shows(action)` for the row and `overflows(action)` for the
More menu. Keep stable command IDs and keyboard bindings in either location.
`ToolbarAction::ALL` gives retention priority. The host chooses visual order.
Bind `ToolbarAction::Help` to the bundled `DOCUMENTATION` template. Reuse its
open tab, including any edits. Touch hosts put `Icon::Help` beside the title
in the status row, so it takes no space from the mode switch.
If `needs_scroll()` is true, keep More at its full target size in a scrollable
row. The resolver does not install event handlers.

### Shared GPUI surfaces

Touch hosts place [`workspace_status` and `mode_strip`](src/surfaces.rs)
above the document and `workspace_footer` below it. Reserve `metrics::TOUCH_HEADER`
for the two 48 px rows. Reserve `density.bar_height()` below the source for
editing commands. A paginated Read view needs no footer reservation. The title opens
Documents. Use `TouchHeader::resolve` with the contiguous toolbar width, dirty state, focus availability, diagnostics and word count preference. Diagnostics and Save take priority over optional shortcuts. Actions holds file operations, including explicit Save. Bind a
`mode_button` for each mode inside the strip. The selected underline fades in
over 140 ms without moving the hit area. The single-row `workspace_header`
uses the toolbar priority rules above for compact pointer windows.

Use `metrics` for interface typography, spacing and page gutters. `Icon::paint`
renders a 22 px glyph. `Icon::sized` scales the stroke and path together.
`document_title` maps example filenames to their template labels and leaves
other filenames intact. Keep the original filename for storage and tooltips.

The footer callback receives an `EditingAction`, accessible label and styled button.
In Read and Split, mount [`PageControls::dock`](src/reader.rs) last in the
paginated preview, above the paper. Pass the measured pane width in logical
pixels, zero-based current page and zoom limits. The host binds `ReadingAction`.
The preview centres the dock with `DOCK_INSET` below it. Add `DOCK_CLEARANCE`
only to the end of the scroll range while visible. Omit the dock in focus mode,
minimaps, panes below 128 px high and HTML views. Keep secondary actions in
More. Set `env.paginated = false` for HTML.

Android and touch browsers share these surfaces. Compact pointer windows use
the responsive header and a status line below the document. Wide pointer
windows keep their title bar, resizable panels and floating preview dock.
The [iOS bridge](../../apps/ios/src/workspace.rs) passes the same layout
decisions to SwiftUI. System insets already consumed by a host view are zero
in the environment supplied to Rust.

## Composition

Use `Density::Touch` for 48 logical pixel touch targets or `Density::Compact` for pointer layouts. Pass stable element IDs and human-readable labels. Add listeners at the point of composition. A muted action should omit the click listener.

The desktop and browser host in `apps/editor` places the mode switch in a title bar, supplies the supported preview formats and translates component events into editor commands. The Android host in `apps/android` uses the same mode switch and action controls in a touch layout. It can apply `syntax_style` directly to a platform input while the desktop editor uses `highlight_style`.

`Preferences::parse` accepts the host's supported formats in preference order. Persistence stays with the host. Keep the indices in `TEMPLATES` stable because saved shortcut identifiers include them.

The [iOS build](../../apps/ios/shared-ui.rs) reads the platform-independent
[icon paths](src/icon_paths.rs) and [light palette](src/color.rs) directly.
Keep these modules free of GPUI imports. Both painters use the same 24-unit paths with a 1.8-unit stroke before scaling.

## Checks

```sh
cargo test --locked -p notem-ui --test responsive
cargo test --locked -p notem-ui -p notum-editor
cargo check --locked -p notum-editor --target wasm32-unknown-unknown
cargo run --locked -p notum-editor -- --headless-smoke-test
```
