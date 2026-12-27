# Notum for iPhone and iPad

On iOS 17 and later, Notum opens a local, editable copy of
[Kitchen Sync](../../examples/kitchen-sync.notum) in Read mode. Opening a
`.notum` file from Files selects that manuscript instead.

## Edit and read

- Use the folder to open a self-contained UTF-8 manuscript. Choose **+** for
  a blank document or a fresh example. New files live in the app's Documents
  folder. Tap the filename to switch open documents.
- **Save** writes the current document. A dot and purple Save icon mark pending
  changes. iOS also autosaves. **Actions → Save as** exports a copy and leaves
  the current document open. **Export PDF** writes the successful preview.
- **Write** offers undo, redo, bold, italic, insertion and find/replace.
  **Split** stacks source and preview on narrow screens and places them side
  by side above 610 points. On phones the footer keeps page and zoom controls.
  Editing tools are available through **Actions**. Wide screens show both rows
  of controls together.
- In **Read** and **Split**, use the arrows to change pages or tap the page
  number for a searchable page list. Pinch or use − and + to zoom from
  100% to 500%. Tap the percentage to fit the widest page to the screen.
- Under **… → Settings**, adjust source text size, word count, preview delay,
  split proportions and linked scrolling. Linking maps the source scroll
  fraction to a page, so it is approximate and works in one direction.
  Use ⌘1/2/3 for modes, ⌘O to open, ⌘S to save and ⌘K for Actions.

## Build

Use an Apple silicon Mac with full Xcode, its iOS SDK, and rustup. Complete
Xcode's first launch. From the repository root run the following commands.

```sh
export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
cargo fetch --locked
cargo test --locked --offline -p notum-ios
apps/ios/smoke.sh
apps/ios/build.sh device
apps/ios/build.sh simulator
```

The [workspace workflow](../../.github/workflows/workspace.yml) runs the Swift
smoke test and both unsigned builds on the same macOS runner as the desktop
checks. It supplies the workspace version and leaves release publishing unchanged.
The apps are under `build/ios/Build/Products/Release-{iphoneos,iphonesimulator}/Notum.app`.
Building requires only the SDK. To run, open [Notum.xcodeproj](Notum.xcodeproj)
and select an installed ARM64 simulator, or choose a development team and a
unique bundle identifier for a connected device.

## Integration

SwiftUI composes the mobile controls. The Xcode build uses
[shared-ui.rs](shared-ui.rs) to generate Swift drawing paths and colours from
the same [icon geometry](../../crates/notem-ui/src/icon_paths.rs) and
[palette](../../crates/notem-ui/src/color.rs) as Android. UIDocument handles
coordinated file access and autosave. PDFKit handles selection, links and zoom.

The Xcode build phase invokes Cargo for the selected SDK. The workspace's
`notum-ios` static library uses the CLI's typed page and PDF pipeline with
bundled fonts. [Bridge.h](Notum/Bridge.h) accepts one borrowed UTF-8 buffer
and synchronously returns either PDF bytes or a diagnostic through a callback.
Swift copies the result before the callback returns. No allocator is shared.
The macOS smoke test exercises this same Swift bridge with Kitchen Sync,
a missing include and a valid edit after the failure.

Write and Split use a native UITextView. The separate highlighting actor
runs the shared Rust syntax highlighter after 100 ms of inactivity, even when
the manuscript cannot compile. The bridge converts byte ranges to UTF-16
and lends Swift the styles for one callback. UIKit applies attributes only
to the matching revision and leaves marked text alone during composition.
Dark mode lightens the shared colours for contrast.

Each document serializes compilation on a Swift actor after a configurable pause (250 ms by default).
A revision gets a full layout. Superseded results are ignored and an error
leaves the last successful PDF visible. The 16 MiB source limit applies.
The compiler receives no project folder, so sibling images, includes and
bibliographies are unavailable. Preview and export currently support PDF only.

For an interactive check, open Kitchen Sync, zoom a page, introduce a missing
include and tap Preview error to inspect the diagnostic with the last good PDF retained.
Undo the edit, then close and reopen the document to check persistence.
