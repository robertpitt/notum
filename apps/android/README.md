# Notum editor for Android

This ARM64 prototype uses the [shared GPUI design system](../../crates/notem-ui/README.md)
and the desktop Rust compiler. New workspaces open the bundled
[handbook](../../docs/documentation.notum) in Read mode. Tap **?** to return to
its tab or reopen it. Typesetting and export run on the device.

## Edit a document

- Tap the document title or menu icon to open **Documents**. Choose **Open**
  for a UTF-8 Notum or Markdown file or **New document** for a blank, template
  or example. Both commands are also available in **Actions**.
- **Write** uses Android keyboard input, text selection and clipboard operations.
  In Write or Split, flick the source to coast and tap to stop.
  Syntax colours, snippets and formatting come from Rust. Wider layouts add a page minimap.
- **Split** places the live preview below the source on phones and beside it
  on wider screens. Tap the paginated preview to jump to the corresponding source.
  In Split and Read the page and zoom controls float over the paginated
  preview. Editing controls stay below the source. On short previews use
  **Actions** for page navigation and zoom.
  Change linked scrolling, preview delay and text size under **Actions → Settings**.
- **Read** supports scrolling and pinch zoom. On a paginated preview, double-tap
  to zoom, tap the zoom percentage to fit, or use the page arrows. Tap the
  page number to open the outline. Tap the expand icon for **Focus reading**.
  Tap the page, press Back or choose **Exit focus** to restore the controls.
  Choose SVG, PNG, PDF or HTML under **Settings**.
- **Actions** (…) contains Find and Replace, editing tools, command help,
  completion suggestions, insertions, references, diagnostics and quick fixes.
  Use its search button to filter commands. A connected keyboard can use
  Ctrl+K for Actions, Ctrl+1/2/3 for modes, Ctrl+O to open and Ctrl+S to save.
  Reassign bindings under **Settings → Keyboard shortcuts**.
- **Save** writes the current source. The first save of a new document asks
  for a destination. **Save as** creates a separate copy. A dot beside the
  filename and a purple Save button indicate unsaved edits. If another editor
  changed the original, use **Save as** to preserve both copies.
- **Actions → Export** generates PDF, HTML or the current SVG or PNG page.
  Choose **All SVG pages (.zip)** or **All PNG pages (.zip)** to save
  the complete set in document order. Files start at `page-1.svg` or
  `page-1.png`. If the ZIP exceeds 64 MiB the export stops before saving.
  Export leaves the source and its saved state alone.

## Project exchange and printing

Open a `.notum-project` with **Open**. Each import creates a private
working copy. **Save project copy…** under **Actions → Export** packages
the current root with its referenced fragments, bibliography, data and
artwork. Save an ordinary source file separately when you need one.
Transfers accept up to 128 files and 32 MiB of payload. Approved project
fonts include their licence and permission record. Reopen a source folder
to refresh its snapshot after editing a companion.

**Actions → Edit included file in a copy…** lists referenced Notum
chapters, bibliographies and CSV files. Choose one, edit it and tap
**Build copy** to open a separate private project tab. Failed builds leave
the field open for correction. The original snapshot and unsaved root
edits stay in their own tab. Finish the edit before leaving this dialog.
Its text is only checkpointed after the new copy opens.

Use **Compare project copies…** to reconcile independent edits. Select the
shared original, your exported copy, then the incoming transfer. One-sided
edits combine automatically. Choose one side for all whole-file conflicts
before saving a new transfer. Reopen the result separately. Export any open
drafts first, since the comparison reads only the three selected packages.

Choose **Review project outputs…** for a root with shared settings such as
`main.notum.settings.json`. Check the requested formats, template and
profile hashes. Confirm before building a local delivery ZIP up to 64 MiB.
Select matching ICC files when requested. The app rejects changed settings
and mismatched profiles. It never runs a build request on import.

For specialist PDFs, provide a title. PDF/A-2u also needs an RGB ICC
profile. A press proof needs RGB then printer CMYK profiles, a named
printing condition and positive bleed inside the sheet. ICC profiles may
be up to 16 MiB each. Check PDF/UA-1, PDF/A-2u and PDF/X-4 independently
before publication, including human accessibility and printer review.

Choose a LaTeX template to export an editable ZIP. **Recompile a LaTeX
ZIP…** accepts a Notum ZIP containing `main.tex` and its companions (up to
32 MiB, uncompressed STORE entries). If editing elsewhere, preserve file
names and choose STORE when repacking. Select a trusted private
`.notum-tex` kit up to 96 MiB to create a local PDF proof. Review warnings
before saving. This needs a current WebView, sufficient memory and matching
pinned engines, publisher classes and fonts in the kit. The worker has a
60-second processing limit. No kit ships in this app. See the
[mobile checks](../../private/docs/verification/mobile/README.md) for setup
and repeatable trials.

## Run

Use JDK 17, Android SDK Platform 34, Build Tools 34.0.0, platform-tools and an
Android NDK (tested with 26.1.10909125). Set `ANDROID_HOME` to the SDK root.
From the repository root, prepare the pinned Rust toolchain once.

```sh
rustup target add aarch64-linux-android
cargo install cargo-ndk --version 4.1.2 --locked
```

Connect an ARM64 device or start an ARM64 emulator with Vulkan. Then run

```sh
./apps/launch-android.sh
```

Set `ANDROID_SERIAL` if several devices are connected. To build just the APK,
run `./gradlew :app:assembleDebug` in [platform/android](platform/android).
Gradle runs Cargo and writes `app/build/outputs/apk/debug/app-debug.apk`.
The Android crate has its own lockfile so its pinned backend stays isolated
from desktop and web builds.

## What's new in 0.1.1

### Drafts and tabs

Notum checkpoints open tabs in app-private storage. Reopening after process
death restores unsaved source, the active tab, reading mode, split proportions,
cursor and paginated preview position and zoom. A separate editor history
restores selection, source scroll position and undo when the text still
matches. **Save** writes to the original document. Closing a dirty tab still
requires a decision to save or discard the draft.

The current file is checked when you resume the app or return to its tab.
If the file changed elsewhere, you can reload a clean tab, keep your local
version, or save a copy. A dirty tab cannot reload over local edits.
The provider is checked again immediately before writing.

### Files, folders and sharing

- Open a Notum or Markdown document from a file manager. Send text or a
  document to Notum through Android's share menu. Read-only imports, shares
  and dropped files open as separate drafts.
- Choose **Actions → Open project folder** and select a top-level manuscript
  to resolve relative includes, bibliographies, data and images. The app
  creates a bounded private snapshot. Reopen the project to refresh assets.
- Under **Actions → Export**, choose **Share PDF**, **Share current page as
  PNG** or **Share current page as SVG**. Only the selected export receives
  a temporary read grant.

### Editing and navigation

- Tap a gutter triangle to fold a multiline command or fenced code block.
  **Ctrl+Shift+[** toggles a fold and **Ctrl+Shift+]** expands all folds.
  Folding keeps the complete source available to the compiler and clipboard.
- Select text for bold, italic, comment and fold actions. The keyboard strip
  includes paired delimiters, headings, inline maths, undo and redo.
- Split mode uses separate panes around a reported folding hinge. On other
  screens use **Settings → Change split proportions** to cycle between
  60/40, 40/60 and 50/50.
- Use a pen or mouse to point, tap and drag. Scroll with the wheel, hold
  Shift for horizontal motion or Ctrl to zoom at the pointer.
- GPUI requests unbuffered touch delivery and the display's high refresh
  mode where available. Android chooses the active refresh rate. SVG and PDF
  previews render additional detail at high magnification. When an edit fails,
  the last good pages stay visible and stale exports remain disabled.
- Android's accessibility service can inspect and activate GPUI controls
  and scroll menus. With TalkBack touch exploration enabled, focus the
  current page in Read or Split. A single text view presents the page number,
  prose in reading order, illustration descriptions, captions and equations.
  Fractions identify the numerator and denominator, scripts identify their
  position and tables in equations announce rows and cells. Use **Next page**
  and **Previous page** to move between sheets in Read. The source editor
  and HTML view expose their native Android trees.

## Unsigned release APK

The [workspace workflow](../../.github/workflows/workspace.yml) tests input
handling, checks Rust for ARM64 and compiles Java on ordinary pushes to
`main` and on pull requests. A push that increases `[workspace.package].version`
in the [root manifest](../../Cargo.toml) builds the unsigned APK and publishes
it with its SHA-256 checksum alongside the desktop packages.

To prepare a release, run `python3 .github/scripts/version.py bump X.Y.Z` from
the repository root with the next version. This updates both Cargo manifests
and lockfiles, sets Android's `versionName`, increments `versionCode` and
updates the download links. Review and commit the changes together.

To build the same unsigned APK locally, run from the repository root

```sh
cd apps/android/platform/android
./gradlew --build-cache :app:assembleRelease
```

The output is `app/build/outputs/apk/release/app-release-unsigned.apk`.
Android requires a signature before installation. For device testing,
`./apps/launch-android.sh` from the repository root builds and installs
the debug APK with the local debug key.

## Emulator setup

The test device was a Pixel 4 API 33 ARM64 virtual device with Android Emulator
37.3.10 on Apple Silicon. Use the name of your own AVD in this command.

```sh
"${EMULATOR:-$ANDROID_HOME/emulator/emulator}" -avd Pixel_4_API_33 \
  -read-only -no-snapshot -gpu host -feature Vulkan
```

On this Mac, emulator 32.1.15 stalled in SwiftShader's Vulkan pipeline creation.
Emulator 37.3.10 selected the Apple GPU through Vulkan. Set `EMULATOR` to a
local executable when the installed SDK lacks working host Vulkan support.

## Verify

From this directory, run the page rendering tests, viewport tests and Android checks.

```sh
cargo test --locked --lib
cargo fmt --check
cargo ndk -t arm64-v8a -P 26 clippy --locked --lib -- -D warnings
```

The [editor tests](platform/android/app/src/androidTest/java/dev/notum/android/EditorTest.java)
exercise keyboard input, Unicode, highlighting, undo, flick scrolling in Split,
Activity recreation with unsaved changes, save conflicts and reopening.
The `exportAllPages` test uses Actions → Export on a two-page draft. It
checks the ordered SVG and PNG entries from the saved archives.
They substitute the picker result and use real Android content streams with
a temporary file. The `readIllustrationAndEquation` test requests touch
exploration through Android UI Automation, reads the actual virtual page
node, navigates both pages and checks an invalid edit and repair. Verify
pronunciation and gestures separately with TalkBack on hardware.
The [reader test](platform/android/app/src/androidTest/java/dev/notum/android/ReaderTest.java)
checks rendered pixels after pinch and swipe gestures. Use a portrait emulator
with default shortcuts and SVG preview. From `platform/android`, set
`ANDROID_SERIAL` to the test emulator if multiple devices are attached.

```sh
./gradlew :app:assembleDebug :app:assembleDebugAndroidTest
adb install -r app/build/outputs/apk/debug/app-debug.apk
adb install -r app/build/outputs/apk/androidTest/debug/app-debug-androidTest.apk
adb shell am instrument -w dev.notum.android.test/androidx.test.runner.AndroidJUnitRunner
```

Use a disposable test installation for the process recovery check. The
[session test](platform/android/app/src/androidTest/java/dev/notum/android/SessionTest.java)
creates a Unicode draft in Split, then checks the draft, selection and undo
stack in a fresh process. Run each phase separately.

```sh
adb shell am instrument -w -e phase write -e class 'dev.notum.android.SessionTest#processRecovery' dev.notum.android.test/androidx.test.runner.AndroidJUnitRunner
adb shell am force-stop dev.notum.android
adb shell am instrument -w -e phase read -e class 'dev.notum.android.SessionTest#processRecovery' dev.notum.android.test/androidx.test.runner.AndroidJUnitRunner
```

To compare Android's Rust export path with the CLI on a development host, set `NOTUM_ANDROID_PAPER` to the reference paper package, `NOTUM_ANDROID_RGB` and `NOTUM_ANDROID_CMYK` to approved profile paths, and `NOTUM_ANDROID_OUTPUT` to a fresh directory. From `apps/android`, run `cargo test --locked --offline --lib transfer_paper_for_review -- --ignored`. This test is separate from application and device checks.

## Measure the bridge

Run the [release comparison](benchmark-bridge.sh) from the checkout root with
an unlocked, dedicated ARM64 emulator or test device. The script builds the
given revision and the working tree with the same target and release settings.
It installs debug-signed **release** builds as `dev.notum.android.bridgebench`
and `dev.notum.android.bridgebench.test`, resetting the benchmark app's data
between trials and leaving the usual Notum package untouched. It writes
the APKs, logs and summary under an isolated `build/android-bridge.*` directory.
Allow space for a second Rust build.

```sh
ANDROID_SERIAL=emulator-5566 apps/android/benchmark-bridge.sh f9615ca
```

The [instrumentation](platform/android/app/src/androidTest/java/dev/notum/android/BridgeBenchmark.java)
is opt-in. Each process starts from Kitchen Sync. Each motion case warms up
with 100 moves and times 400 synchronous SurfaceView calls with 5 ms sleeps
between injections. Events are constructed before starting the timer.
The cursor test invokes the posted reporter at the end of the document.
The edit test replaces its final UTF-16 unit with alternating ASCII letters
through the live Editable. Each editor case warms up 30 times and records
120 calls with 8 ms sleeps. Edit time includes Android editor and watcher work.
The reporter lookup, time waiting on the UI looper and the subsequent
asynchronous work are outside the timers.

For each of three rounds, run the original then the replacement, then swap
both the build and gesture orders. [Summarize](summarize-bridge.py) each
statistic by its median across the six runs per build. This keeps every
process equally weighted. The script checks that the manuscript and measured
sample counts match.

### Reference results

On an API 33 ARM64 emulator (1080 × 2280, Apple M2 Max), the comparison
against `f9615ca` used GPUI 0.3.0, NDK 26.1.10909125, target API 26 and
106,323 UTF-16 units of Kitchen Sync. Times are microseconds per callback.

| UI work | Original median | New median | Reduction | Original p95 | New p95 |
|---|---:|---:|---:|---:|---:|
| One-finger move | 60.10 | 52.38 | 12.9% | 138.21 | 110.50 |
| Two-finger move | 20.02 | 18.10 | 9.6% | 40.27 | 32.67 |
| Cursor report | 293.00 | 21.94 | 92.5% | 492.98 | 49.35 |
| Single-unit edit | 1,288.31 | 729.79 | 43.4% | 1,954.77 | 1,429.58 |

All 12 trials completed. Every motion call had to return success. The new
one-finger median was lower in five of the six pairs. Individual runs varied,
including one original one-finger median of 25.25 µs and one new two-finger
p95 of 59.08 µs. Compare like gestures across builds. The active GPUI
workload differs between a pan and a pinch. These are emulator UI-thread
times only. They exclude queue residence, frame production, presentation
and any measurement of the separate NativeActivity example.

## How it works

The [shared workspace resolver](../../crates/notem-ui/README.md#responsive-workspace)
places source, preview, minimap and menus. Android supplies a touch viewport,
system text scale, separating folds and the saved split ratio. System bars and
the soft keyboard already reduce the measured content area through Android's
`adjustResize`. The native editor and its keyboard tools share the resolved
source bounds. GPUI and the HTML view use the same preview rectangle.

[MainActivity](platform/android/app/src/main/java/dev/notum/android/MainActivity.java)
embeds [GpuiSurfaceView](../../crates/gpui-android/java/dev/gpui/android/GpuiSurfaceView.java)
under Android's native controls. [gpui-android](../../crates/gpui-android/src/platform.rs)
owns surface attachment, input and gesture dispatch. A one- or two-finger
sample crosses JNI once using primitives. One bounded queue transfers it
to the GPUI looper. The window recognizes ordinary gestures. Both contacts
must be in the preview to start a pinch. Each move updates the center and
scale together. The [pinned mobile host](https://github.com/itsbalamurali/gpui-mobile/blob/a6d4262a4d2b5cb75faf609b9e325e4df08f78c4/src/android/host.rs)
retains its process-lived render thread, frame scheduler and GPU surface
lifecycle. The [whole-window example](../../crates/gpui-android/examples/native.rs)
instead connects NativeActivity's input queue to the same window dispatcher.

The [workspace](src/workspace.rs) keeps separate source snapshots for each tab.
The [document adapter](src/document.rs) uses a Notum editing session to reuse
unchanged pages. A [worker](src/raster.rs) coalesces edits, computes diagnostics
and renders visible pages and neighbours. Each reply carries a revision so stale
results cannot replace a more recent preview. The [GPUI layout](src/lib.rs) composes
the [toolbar](src/toolbar.rs), [menus](src/menu.rs) and preview around a native
[EditText](platform/android/app/src/main/java/dev/notum/android/SourceEditor.java).
The [app JNI code](src/bridge.rs) handles editor and document services.
The [editor adapter](src/edit.rs) applies revisioned UTF-16 changes to UTF-8
source and caches a position for nearby typing. Cursor notifications carry
only the buffer, revision and offset. A missing revision triggers a snapshot.
The editor indexes changed lines locally and snapshots text for highlighting
after the debounce. Rust still clones the current source for the compile worker.
Word counts update with the matching compiler reply.
HTML uses a WebView with scripting and network access disabled. PDF uses
Android's PdfRenderer on the generated document.
The [page description](src/accessibility/reading.rs) combines the compiler's
SVG reading order and embedded MathML with the matching logical blocks.
A background task prepares only the current page. Pending and failed edits
withdraw the page label even when the last successful image remains visible.

## Limits

- A single source is limited to 16 MiB. An individual file grant gives no
  access to siblings. Folder snapshots allow 64 MiB of dependencies, 512
  entries and 16 levels. Hidden files are skipped. A provider may revoke
  access or change a document between the conflict check and the write.
- Checkpoints coalesce edits for 350 ms and request a write after at most
  two seconds of continuous changes. Pausing requests an immediate write.
  Force-stopping during a write can lose the newest edits. The recovery file
  is capped at 128 MiB. Save important work to a document provider.
- The editor supports a single selection. Undo retains up to 128 changes or
  512K UTF-16 units per tab and 32 recent histories on disk. A single edit
  beyond this budget clears that tab's undo stack.
- HTML scrolls independently. SVG and PDF detail overlays use at most two
  16 MiB crops. PNG previews retain the export resolution.
- The experimental AccessKit adapter stays disabled. Native virtual page
  descriptions use English structural cues and a limit of 8,192 UTF-8 bytes.
  A longer description announces truncation. Ambiguous inline formulas in a
  partial paragraph may follow the printed line. Individual formula parts
  and illustration regions have no separate focus targets.
