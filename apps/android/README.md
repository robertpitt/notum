# Notum editor for Android

This ARM64 prototype uses the [shared GPUI design system](../../crates/notem-ui/README.md)
and the desktop Rust compiler. It opens the bundled [Kitchen Sync manuscript](../../examples/kitchen-sync.notum)
in Read mode. Typesetting and export run on the device.

## Edit a document

- Choose **Open** (folder icon) to pick a UTF-8 Notum or Markdown file.
  Use **New** (+) or **Actions → New document** for a blank, template or example.
  Tap the filename to switch between open documents.
- **Write** uses Android keyboard input, text selection and clipboard operations.
  In Write or Split, flick the source to coast and tap to stop.
  Syntax colours, snippets and formatting come from Rust. Wider layouts add a page minimap.
- **Split** places the live preview below the source on phones and beside it
  on wider screens. Tap the paginated preview to jump to the corresponding source.
  Change linked scrolling, preview delay and text size under **Actions → Settings**.
- **Read** supports scrolling and pinch zoom. On a paginated preview, double-tap
  to zoom, tap the zoom percentage to fit, or use the page arrows. Tap the
  page number to open the outline. Choose SVG, PNG, PDF or HTML under **Settings**.
- **Actions** (…) contains Find and Replace, editing tools, command help,
  completion suggestions, insertions, references, diagnostics and quick fixes.
  Use its search button to filter commands. A connected keyboard can use
  Ctrl+K for Actions, Ctrl+1/2/3 for modes, Ctrl+O to open and Ctrl+S to save.
  Reassign bindings under **Settings → Keyboard shortcuts**.
- **Save** writes the current source. The first save of a new document asks
  for a destination. **Save as** creates a separate copy. A dot beside the
  filename and a purple Save button indicate unsaved edits. If another editor
  changed the original, use **Save as** to preserve both copies.
- **Actions → Export** generates a PDF or HTML document or a single SVG or PNG page.
  Export leaves the source and its saved state alone.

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
The newer emulator selected the Apple GPU through Vulkan. To reuse the temporary
37.3.10 installation in this worktree, set
`EMULATOR="$PWD/apps/android/target/emulator/emulator"` before the command above.
That directory is ignored and can disappear after a Cargo clean.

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
They substitute the picker result and use real Android content streams with
a temporary file. The [reader test](platform/android/app/src/androidTest/java/dev/notum/android/ReaderTest.java)
checks rendered pixels after pinch and swipe gestures. Use a portrait emulator
with default shortcuts and SVG preview. From `platform/android`, set
`ANDROID_SERIAL` to the test emulator if multiple devices are attached.

```sh
./gradlew :app:assembleDebug :app:assembleDebugAndroidTest
adb install -r app/build/outputs/apk/debug/app-debug.apk
adb install -r app/build/outputs/apk/androidTest/debug/app-debug-androidTest.apk
adb shell am instrument -w dev.notum.android.test/androidx.test.runner.AndroidJUnitRunner
```

## Measure the bridge

Run the [release comparison](benchmark-bridge.sh) from the checkout root with
an unlocked, dedicated ARM64 emulator or test device. The script builds the
given revision and the working tree with the same target and release settings.
It installs debug-signed **release** builds as `dev.notum.android.bridgebench`
and `dev.notum.android.bridgebench.test`, leaving the usual Notum package untouched. It writes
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

## Prototype limits

- The Android document picker supplies individual files up to 16 MiB. Use
  self-contained manuscripts with embedded assets. Sibling files, relative includes
  and desktop project-folder browsing are unavailable.
- The native source view supports one selection at a time. Desktop code folding
  and multi-cursor editing are unavailable. Switching tabs resets native undo history.
- Save before leaving the app. Settings persist, but Android process termination
  clears open buffers and reading positions. A provider may change a document
  between the conflict check and the write.
- HTML scrolls independently. Paginated previews cap each bitmap at 2048 × 3072
  pixels, so high magnification can appear soft.
- The experimental Android AccessKit adapter remains disabled following a native
  crash during UI Automator inspection. GPUI controls have limited screen reader support.
