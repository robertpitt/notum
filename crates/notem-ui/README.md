# Notum UI

`notem-ui` defines GPUI components, presentation data and editor settings for Notum. Each host chooses which actions to expose, how to arrange them, and how to handle input and storage.

| Layer | What it provides |
| --- | --- |
| Core controls | Semantic colours, vector icons, compact and touch targets, text and icon actions, mode switches, menu rows |
| Workspace | Toolbar, tabs, document title, rail, side panels, command surface, settings controls, status and diagnostics |
| Document | Templates, source styles, page geometry, source mapping, outline, sheet rendering, export encoding |
| Optional `kit` feature | GPUI Kit editor, title bar, filter, navigation rows, preview dock, shortcut panel |

## Composition

Use `Density::Touch` for 48 logical pixel touch targets or `Density::Compact` for pointer layouts. Pass stable element IDs and human-readable labels. Add listeners at the point of composition. A muted action should omit the click listener.

The desktop and browser host in `apps/editor` places the mode switch in a title bar, supplies the supported preview formats and translates component events into editor commands. The Android host in `apps/android` uses the same mode switch and action controls in a touch layout. It can apply `syntax_style` directly to a platform input while the desktop editor uses `highlight_style`.

`Preferences::parse` accepts the host's supported formats in preference order. Persistence stays with the host. Keep the indices in `TEMPLATES` stable because saved shortcut identifiers include them.

The [iOS build](../../apps/ios/shared-ui.rs) reads the platform-independent
[icon paths](src/icon_paths.rs) and [light palette](src/color.rs) directly.
Keep these modules free of GPUI imports. SwiftUI and the GPUI painter both
draw the same 24-point paths with a 1.8-point stroke.

## Checks

```sh
cargo test --locked -p notem-ui -p notum-editor
cargo check --locked -p notum-editor --target wasm32-unknown-unknown
cargo run --locked -p notum-editor -- --headless-smoke-test
```
