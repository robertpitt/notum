<h1 align="center">Notum</h1>

<p align="center">
  Notum helps you create beautiful publications from plain text that’s easy to read and write. Use <code>@grid</code> to arrange content in columns, <code>@plot</code> to turn a function into a graph, and <code>@draw</code> to illustrate an idea. See your words, equations and figures come together on the page as you type.
</p>

<p align="center">
  <a href="#try-notum"><strong>Try Notum</strong></a> ·
  <a href="#features">Features</a> ·
  <a href="#cli">CLI</a> ·
  <a href="#preview-the-examples">Preview the PDFs</a> ·
  <a href="docs/language.notum">Language specification</a>
</p>

![Notum in Split view. The source on the left uses @grid, @draw and @plot to typeset two equations, a unit circle and a graph of sine and cosine on the right.](.github/images/editor.png)

<p align="center">
  <em>From circles to waves</em> ·
  <a href="examples/waves.notum">View the source</a> ·
  <a href="examples/waves.pdf">Preview the PDF</a>
</p>

## Try Notum

**[Open Notum in your browser](https://robertpitt.github.io/notum/)** to read and edit the 39-page [documentation](docs/documentation.notum) without an account. Your manuscript stays in the browser. Use **Download** to save your changes before you leave.

Download for **[macOS · Apple Silicon](https://github.com/robertpitt/notum/releases/latest/download/notum-0.1.0-aarch64-apple-darwin.tar.gz)** or **[Linux · x86-64](https://github.com/robertpitt/notum/releases/latest/download/notum-0.1.0-x86_64-unknown-linux-gnu.tar.gz)**.
Unpack it and run this in the extracted folder. The fonts and example are included, so you can work offline without installing Rust or TeX.

```sh
./notum editor
```

You’ll see [Kitchen Sync](examples/kitchen-sync.notum), an editable 24-page guide. **Click the title in the preview** to jump to its source. Change `@title { Kitchen Sync }` to `@title { My Cookbook }` and watch the page update.

> [!NOTE]
> **Notum 0.1 is a work in progress.** The language and page layout may change between builds. [Report a problem](https://github.com/robertpitt/notum/issues) with a small example of what you tried.

## Features

- **Live preview** — Click a paragraph on the page to find its source. If an edit breaks the layout, the last good preview stays visible while you fix it.
- **Markdown and Notum** — Open an existing Markdown file or use `.notum` for precise control over typography, columns, page headers and reusable layouts.
- **Equations and citations** — Write inline maths, number equations, cite sources and link to figures, tables and sections by name.
- **Charts and diagrams** — Turn a table into a chart, plot a function or draw a diagram directly in your manuscript.
- **Offline export** — Save a PDF, HTML document or SVG page in the editor. The CLI also exports PNGs and can build all four formats at once.

## CLI

To try the command line without opening the editor, turn the bundled example into a PDF.

```sh
./notum pdf examples/kitchen-sync.notum
```

Open `build/pdf/kitchen-sync.pdf` and use the links on page one to jump to a topic.

| Task | Command |
|---|---|
| Check the document and page layout | `./notum check examples/kitchen-sync.notum` |
| Preview page 12 as a PNG | `./notum preview examples/kitchen-sync.notum --page 12` |
| Export a web page | `./notum html examples/kitchen-sync.notum` |
| Show command-line help | `./notum --help` |

To export every format in one pass, run the following command. You’ll find the results in `build/kitchen-sync/`.

```sh
./notum build examples/kitchen-sync.notum --format pdf,html,svg,png
```

## Preview the examples

Open any PDF on GitHub to see the finished pages, then follow the source link to see how they were made.

| Preview PDF | Inside | Source |
|---|---|---|
| [**From circles to waves**](examples/waves.pdf) | The one-page example shown above, with equations, a diagram and a plot | [waves.notum](examples/waves.notum) |
| [**Kitchen Sync**](examples/kitchen-sync.pdf) | A 24-page tour of typography, equations, charts and page layouts | [kitchen-sync.notum](examples/kitchen-sync.notum) |
| [**FOLD**](examples/fold.pdf) | An 8-page pocket journal about the Möbius strip, with two foldouts | [fold.notum](examples/fold.notum) |
| [**Graphics**](examples/graphics.pdf) | 36 pages of scientific diagrams, probability distributions and plots | [graphics.notum](examples/graphics.notum) |

### Inside Kitchen Sync

| [Equations · p. 7](.github/images/kitchen-sync-7.png) | [Charts · p. 12](.github/images/kitchen-sync-12.png) | [Vector drawings · p. 19](.github/images/kitchen-sync-19.png) |
|:---:|:---:|:---:|
| [![Inline maths, numbered equations, matrices and integrals](.github/images/kitchen-sync-7.png)](.github/images/kitchen-sync-7.png) | [![Six charts comparing wait times and kitchen demand](.github/images/kitchen-sync-12.png)](.github/images/kitchen-sync-12.png) | [![Geometric constructions, Bézier curves and kitchen vessels](.github/images/kitchen-sync-19.png)](.github/images/kitchen-sync-19.png) |

## A first manuscript

Save this as `supper.notum`.

```text
@title { Supper for six }

# Garden pea risotto

Allow **80 g** of rice per person.

@equation { 6 \times 80 = 480 }
```

Build a printable PDF and a web page together.

```sh
./notum build supper.notum --format pdf,html
```

Both files land in `build/supper/`. Already have a Markdown file? Open it with `./notum editor notes.md`.

<details>
<summary>Running from a source checkout?</summary>

With Rust installed through rustup and the native build tools for your platform, run `./notum editor` from the repository root. The first run downloads dependencies and compiles the editor. The [workflow](.github/workflows/workspace.yml) lists the Linux development libraries.

The experimental [ARM64 Android editor](apps/android/README.md) opens and saves self-contained Notum and Markdown documents through Android's system picker. Run `./apps/launch-android.sh` with a connected device after setting up the Android toolchain. The mobile, browser and desktop editors compose their interfaces from [the shared GPUI components](crates/notem-ui/README.md).

For the experimental browser editor, install the Wasm target and the binding generator once, then start the local server.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.131 --locked --root build/wasm-tools
./notum web
```

Open [Notum on localhost](http://127.0.0.1:8080/) in a desktop browser with WebGPU or WebGL2. The documentation opens first and everything runs in the browser. Use **Open** for a self-contained Notum or Markdown file and **Download** to keep a copy of your edits before reloading. The web editor has an Outline sidebar and cannot read neighbouring project files. Use `./notum web --build` to generate just the static files under `build/web/`.

</details>

[Read the documentation source](docs/documentation.notum) · [Read the v0.1 language specification](docs/language.notum) · [Explore the examples](examples/) · [View releases and checksums](https://github.com/robertpitt/notum/releases)
