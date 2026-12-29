# Notum for iPhone and iPad

On iOS 17 and later, Notum opens the [handbook](../../docs/documentation.notum)
in Read mode. Tap **?** to return to it or reopen it. Each release keeps an
editable copy in its own Notum folder in Documents. Opening a
`.notum` file from Files selects that manuscript instead.

## Edit and read

- Use the folder to open a self-contained UTF-8 Notum or Markdown manuscript or
  a `.notum-project` transfer. Choose **+** for
  a blank document or a fresh example. New files live in the app's Documents
  folder. Tap the filename to switch open documents.
- **Save** writes the current document. A dot and purple Save icon mark pending
  changes. iOS also autosaves. **Actions → Save as** exports a copy and leaves
  the current document open. Before an overwrite the app compares the file
  with the saved bytes, including during autosave. A conflict keeps the draft
  open. Save a copy before choosing **Discard changes and close**.
- **Write** offers undo, redo, bold, italic, insertion and find/replace.
  **Split** stacks source and preview on narrow screens and places them side
  by side from 600 available points at the default text scale. The split can
  also turn horizontal when the keyboard leaves little height. Editing controls
  stay in the footer. Page and zoom controls float at the bottom of the PDF
  preview in Split and Read. For very short previews use **Actions**.
- **Actions** also lists the three modes and file commands when text or window
  size leaves too little room in the header. On large iPads, tap the filename
  or Documents icon to toggle the persistent document list. It collapses when
  the window shrinks and returns when the window grows.
- In **Read** and **Split**, use the arrows to change pages or tap the page
  number for a searchable page list. Pinch or use − and + to zoom from
  100% to 500%. Tap the percentage to fit the widest page to the screen.
- Under **… → Settings**, adjust source text size, word count, preview delay,
  split proportions and linked scrolling. Linking maps the source scroll
  fraction to a page, so it is approximate and works in one direction.
  Use ⌘1/2/3 for modes, ⌘O to open, ⌘S to save and ⌘K for Actions.

## Projects and publishing

Choose **Actions → Open project folder** and a folder available offline in
Files. Pick the root manuscript. Its containing directory supplies relative
includes, bibliography, CSV and artwork. Use **Browse** to edit a chapter,
save it and switch back to the root. Use **Refresh project** for external
changes. An individually opened file has no access to its siblings. To
reopen a project after quitting, pick the folder again.

**Export project** lists the manuscript and dependencies alongside file
sizes, SHA-256 digests and the bundled font fingerprint. Review the list
and distribution rights before writing a portable copy. The importer
checks paths, sizes, file types, digests and any supplied font fingerprint.
Opening a transfer compiles from an isolated copy in memory, then adds a new
working folder to Documents. Reopening the same package creates another
copy. It does not merge changes. To resume local edits, open the existing
working folder. Transfers contain up to 128 files and 32 MiB of payload.
Approved project fonts include their licence and permission record.

**Compare project copies** asks for the shared original, your exported
version and the incoming transfer. It lists changed files. One-sided edits
combine automatically. If both sides changed a file differently, explicitly
pick the local or incoming side for all conflicts. Save the combined result
as a new transfer and reopen it for review. The comparison uses the selected
snapshots. Export any open edits before comparing.

For projects with a shared `main.notum.settings.json` beside `main.notum`,
open **Review project outputs**. Check the requested formats, template,
publication details and any profile hashes. Select the required local ICC
files, then confirm to build a single delivery ZIP up to 64 MiB. Changed
settings or mismatched profiles stop the build. Opening a transfer never
starts these exports.

The app checkpoints dirty source privately after a 300 ms pause and when
leaving the foreground. After an interrupted session, **Documents** and
**Actions** offer surviving drafts. Recovery moves the source into a new
folder in Documents. Reconcile it with its original project separately.
Checkpoints contain no adjacent files or permissions.

**Actions** exports PDF, standalone HTML, the current SVG or PNG page, or
an editable LaTeX ZIP using any of the ten templates. Choose **Export all SVG
pages (.zip)** or **Export all PNG pages (.zip)** for a complete set of up to
64 MiB, in document order starting at `page-1.svg` or `page-1.png`. Read the generated
source comments and obtain any missing classes before compiling. The
**Specialist PDFs** panel takes a publication title, plus a local RGB ICC
profile for PDF/A-2u and press proofs. Press proofs also need a CMYK printer
profile, printing condition and bleed. Check the resulting files with
independent validators, assistive technology and a printer. These controls
alone establish no conformance or PDF/X-4 certification. ICC files are
limited to 16 MiB each.

**Actions → Recompile a LaTeX ZIP** makes an offline PDF proof of the
exported source. Choose a Notum ZIP containing `main.tex` and its companions
(up to 32 MiB, uncompressed STORE entries), then a trusted private
`.notum-tex` kit up to 96 MiB. If you edit the source elsewhere, preserve
the file names and use STORE when saving the ZIP. Check warnings before
saving the PDF. The local WebKit worker has a 60-second processing limit.
It requires sufficient memory, the matching pinned engines and all needed
classes and fonts in the kit. No kit ships in this app. See the
[mobile checks](../../private/docs/verification/mobile/README.md) for
setup, repeatable trials and remaining device checks.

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

With a booted ARM64 iOS simulator run `apps/ios/smoke.sh --simulator UDID`
to add UIDocument creation, save, external conflict and close tests. Either
smoke command also accepts a pair of trailing arguments, a local project
package and a new output package, to check import and re-export. It uses the
host filesystem for fixtures. Interactive Files permissions, signing,
accessibility and physical device behaviour require separate checks.

The [workspace workflow](../../.github/workflows/workspace.yml) runs the Swift
smoke test and both unsigned builds on the same macOS runner as the desktop
checks. On a version bump, it attaches two ARM64 downloads and their SHA-256
checksums to the [GitHub release](https://github.com/robertpitt/notum/releases).
The unsigned device IPA requires signing and provisioning before installation
on an iPhone or iPad. The simulator ZIP contains `Notum.app` for Apple silicon.

The apps are under `build/ios/Build/Products/Release-{iphoneos,iphonesimulator}/Notum.app`.
Building requires only the SDK. To run, open [Notum.xcodeproj](Notum.xcodeproj)
and select an installed ARM64 simulator, or choose a development team and a
unique bundle identifier for a connected device.

## Integration

SwiftUI composes the mobile controls. The Xcode build uses
[shared-ui.rs](shared-ui.rs) to generate Swift mode identifiers and labels,
touch dimensions, drawing paths and colours from the shared resolver and
the same [icon geometry](../../crates/notem-ui/src/icon_paths.rs) and
[palette](../../crates/notem-ui/src/color.rs) as Android. UIDocument handles
coordinated file access and autosave. PDFKit handles selection, links and zoom.

The [Rust layout bridge](src/workspace.rs) imports the renderer-independent
[workspace resolver](../../crates/notem-ui/src/layout/mod.rs) directly.
SwiftUI supplies the window size in points after keyboard and safe areas,
the Dynamic Type scale, measured mode switch width and the requested split
and sidebar state. The returned value supplies pane dimensions, header and
footer controls, bar sizes and panel style. SwiftUI keeps the same text and
PDF views through a change of split axis. Write mode leaves the whole body
to the text editor because PDFKit supplies a single interactive preview.
The [Swift smoke test](Smoke.swift) checks the C layout result for phone,
large type and tablet measurements.

The Xcode build phase invokes Cargo for the selected SDK. The workspace's
`notum-ios` static library uses the CLI's typed page and PDF pipeline with
bundled fonts. [Bridge.h](Notum/Bridge.h) accepts a borrowed UTF-8 source buffer, optional
scoped directory and caller-selected output and synchronously returns
bytes or a diagnostic through a callback.
Swift copies the result before the callback returns. No allocator is shared.
The macOS smoke test exercises this same Swift bridge with Kitchen Sync,
missing and changed includes, project transfer, recovery and export checks.

Write and Split use a native UITextView. The separate highlighting actor
runs the shared Rust syntax highlighter after 100 ms of inactivity, even when
the manuscript cannot compile. The bridge converts byte ranges to UTF-16
and lends Swift the styles for one callback. UIKit applies attributes only
to the matching revision and leaves marked text alone during composition.
Dark mode lightens the shared colours for contrast.

Each document serializes compilation on a Swift actor after a configurable pause (250 ms by default).
A revision gets a full layout. Superseded results are ignored and an error
leaves the last successful PDF visible. The 16 MiB source limit applies.
The preview stays in PDFKit. A pending or failed revision blocks export.
The compiler rereads project assets before export and requests a new preview
when the proof has changed.

For an interactive check, open Kitchen Sync, zoom a page, introduce a missing
include and tap Preview error to inspect the diagnostic with the last good PDF retained.
Undo the edit, then close and reopen the document to check persistence.
