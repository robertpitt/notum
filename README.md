<h1 align="center">Notum</h1>

<p align="center">
  Notum turns plain text into typeset pages as you write. Use <code>@grid</code> to arrange content in columns, <code>@plot</code> to graph a function and <code>@draw</code> to illustrate an idea.
</p>

<p align="center">
  Our goal is for Notum to run natively on <strong>Mac, Windows, Linux, Android, iOS and the web</strong>.
</p>

<p align="center">
  <a href="#try-notum"><strong>Try Notum</strong></a> ·
  <a href="#features">Features</a> ·
  <a href="#performance">Performance</a> ·
  <a href="#cli">CLI</a> ·
  <a href="#preview-the-examples">Preview the PDFs</a> ·
  <a href="docs/language.notum">Language specification</a>
</p>

![Notum on macOS shows the source beside a unit circle and a graph of sine and cosine. The Android editor shows the same page in Read view.](.github/images/editor.png)

<p align="center">
  <em>From circles to waves</em> on macOS and Android ·
  <a href="examples/waves.notum">View the source</a> ·
  <a href="examples/waves.pdf">Preview the PDF</a>
</p>

## Try Notum

**[Open Notum in your browser](https://robertpitt.github.io/notum/)** to read and edit the 39-page [documentation](docs/documentation.notum) without an account. The compiler runs locally using WebAssembly, so your manuscript stays in the browser. Use **Download** to save your changes before you leave.

Download for **[macOS · Apple Silicon](https://github.com/robertpitt/notum/releases/latest/download/notum-0.1.0-aarch64-apple-darwin.tar.gz)** or **[Linux · x86-64](https://github.com/robertpitt/notum/releases/latest/download/notum-0.1.0-x86_64-unknown-linux-gnu.tar.gz)**.
Unpack it and run this in the extracted folder. The fonts and example are included, so you can work offline without installing Rust or TeX.

```sh
./notum editor
```

You’ll see [Kitchen Sync](examples/kitchen-sync.notum), an editable 24-page guide. **Click the title in the preview** to jump to its source. Change `@title { Kitchen Sync }` to `@title { My Cookbook }` and watch the page update.

You can also [build the Android prototype](apps/android/README.md#run) for an ARM64 phone or emulator. Native Windows and iOS apps are planned.

> [!NOTE]
> **Notum 0.1 is a work in progress.** The language and page layout may change between builds. [Report a problem](https://github.com/robertpitt/notum/issues) with a small example of what you tried.

## Features

Notum updates the preview as you type. If an edit breaks the layout, the last good preview stays on screen.

| Task | Notum | Typst | LaTeX |
|---|---|---|---|
| Jump to the source | Click the page in Split view | Click the [web preview](https://typst.app/blog/2023/march-update/) | [SyncTeX in Overleaf](https://docs.overleaf.com/navigating-in-the-editor/working-with-the-pdf-viewer/moving-between-the-editor-and-pdf) |
| Use Markdown | Open `.md` files directly | [cmarker](https://typst.app/universe/package/cmarker/) package | [markdown](https://ctan.org/pkg/markdown) package |
| Arrange columns | `@columns` or `@grid` | [columns](https://typst.app/docs/reference/layout/columns/) or [grid](https://typst.app/docs/reference/layout/grid/) | `twocolumn` or [multicol](https://ctan.org/pkg/multicol) |
| Number equations | `@equation` | Set [`numbering`](https://typst.app/docs/reference/math/equation/#parameters-numbering) | [equation](https://www.overleaf.com/learn/latex/Mathematical_expressions) environment |
| Cite sources | Inline BibTeX or a `.bib` file | [BibLaTeX or Hayagriva](https://typst.app/docs/reference/model/bibliography/) | [BibTeX](https://ctan.org/pkg/bibtex) or [biblatex](https://ctan.org/pkg/biblatex) |
| Plot data and functions | `@chart` and `@plot` | [Lilaq](https://typst.app/universe/package/lilaq/) package | [PGFPlots](https://ctan.org/pkg/pgfplots) package |
| Draw diagrams | `@draw` | [Built-in shapes](https://typst.app/docs/reference/visualize/) or [CeTZ](https://typst.app/universe/package/cetz/) | [TikZ](https://ctan.org/pkg/pgf) package |
| Export pages offline | PDF, SVG and PNG | [PDF, SVG and PNG](https://typst.app/docs/web-app/export-and-preview/) | PDF, then [convert to SVG or PNG](https://manpages.debian.org/testing/poppler-utils/pdftocairo.1.en.html) |
| Publish on the web | HTML with MathML | [Experimental HTML export](https://typst.app/docs/reference/html/) | [TeX4ht](https://ctan.org/pkg/tex4ht) for HTML and MathML |

## Performance

We exported the same survey to PDF on an Apple M2 Max, using Tectonic for LaTeX. Each time is the median of nine command-line runs.

| Survey | Notum (ms) | Typst (ms) | LaTeX (ms) |
|---|---:|---:|---:|
| 1 page | 13.0 | 15.9 | 552.0 |
| 10 pages | 17.7 | 24.7 | 561.6 |
| 10 pages with images | 31.6 | 34.1 | 689.9 |
| 100 pages | 58.8 | 104.5 | 732.1 |

On the 100-page survey, Notum finished fastest at **58.8 ms** and LaTeX produced the smallest PDF at **186.5 KiB**.

<details>
<summary>PDF sizes and benchmark method</summary>

| Survey | Notum (KiB) | Typst (KiB) | LaTeX (KiB) |
|---|---:|---:|---:|
| 1 page | 14.2 | 22.1 | 13.0 |
| 10 pages | 43.4 | 85.1 | 30.1 |
| 10 pages with images | 133.2 | 187.9 | 172.8 |
| 100 pages | 323.2 | 707.9 | 186.5 |

We wrote the survey in each tool’s own language, using Latin Modern, US Letter paper, one-inch margins and explicit page breaks. Each page has a heading, eight paragraphs, a numbered equation and a table. The illustrated version replaces four paragraphs on each page with the same PNG.

We ran Notum 0.1.1, Typst 0.15.1 and Tectonic 0.17.0 on macOS. After one warm-up per case, we rotated the order of the tools and started a fresh process for every export. Timings include startup, reading the source and writing the PDF. Tectonic used cached resources and one LaTeX pass.

We checked page counts and extracted text. Line breaks and PDF structure can differ. These timings cover command-line exports of this survey. Live preview uses a separate incremental compiler session.

</details>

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
