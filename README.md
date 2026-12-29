<h1 align="center">Notum</h1>

<p align="center">
  Notum turns plain text into typeset pages as you write. Use <code>@grid</code> to arrange content in columns, <code>@plot</code> to graph a function and <code>@draw</code> to illustrate an idea.
</p>

<p align="center">
  Write on <strong>macOS, Windows, Linux or the web</strong>. Try the mobile prototypes on <strong>iPad, iPhone and Android</strong>.
</p>

<p align="center">
  <a href="https://robertpitt.github.io/notum/"><strong>Try now</strong></a> ·
  <a href="#try-notum">Downloads</a> ·
  <a href="#watch-notum-in-action">Watch the demos</a> ·
  <a href="#features">Features</a> ·
  <a href="#performance">Performance</a> ·
  <a href="#cli">CLI</a> ·
  <a href="#export-a-latex-submission">LaTeX export</a> ·
  <a href="examples/">Example gallery</a> ·
  <a href="docs/language.notum">Language specification</a>
</p>

![Kitchen Sync open in Notum on macOS, Windows (mockup), the web, iPad, iPhone and Android. Desktop and web show the source beside the page. Mobile devices show Read view.](.github/images/editor-family.png)

<p align="center">
  One manuscript on six platforms ·
  <a href="examples/kitchen-sync.notum">Kitchen Sync source</a> ·
  <a href="examples/kitchen-sync.pdf">Preview the PDF</a><br>
  <small>The Windows view is a mockup using the macOS editor.</small>
</p>

## Watch Notum in action

| [![Watch Umbra on YouTube](https://i.ytimg.com/vi/OJL5_CSIi00/maxresdefault.jpg)](https://youtu.be/OJL5_CSIi00) | [![Watch Vortex on YouTube](https://i.ytimg.com/vi/taLT5-PgRkA/maxresdefault.jpg)](https://youtu.be/taLT5-PgRkA) |
|:---:|:---:|
| [**▶ Umbra · 1 min**](https://youtu.be/OJL5_CSIi00) | [**▶ Vortex · 1 min**](https://youtu.be/taLT5-PgRkA) |
| Turn Texas electricity data into charts for a paper on the solar eclipse. | Typeset the Navier–Stokes equations, plot a pulse and draw a vector diagram. |

For sharper text, choose **1080p** or higher under **Settings → Quality** in YouTube.

## Try Notum

**[Open Notum in your browser](https://robertpitt.github.io/notum/)** to read and edit the [Notum handbook](docs/documentation.notum) without an account. The compiler runs locally using WebAssembly, so your manuscript stays in the browser. Use **Download** to save your changes before you leave.

Download Notum to work offline without installing Rust or TeX. To use the commands below, add the folder containing `notum` to your `PATH`.

| Platform | Download | Get started |
|---|---|---|
| Windows x64 | [Desktop editor and CLI (.zip)](https://github.com/robertpitt/notum/releases/latest/download/notum-0.1.7-x86_64-pc-windows-msvc.zip) | Extract the ZIP and open `notum-editor.exe`. Keep the `fonts` folder beside the executables. |
| Windows x64 | [Standalone CLI (.exe)](https://github.com/robertpitt/notum/releases/latest/download/notum-0.1.7-x86_64-pc-windows-msvc.exe) | Rename the file to `notum.exe` and run `notum --help` in PowerShell. Fonts are built in. |
| macOS · Apple Silicon | [Desktop editor and CLI (.tar.gz)](https://github.com/robertpitt/notum/releases/latest/download/notum-0.1.7-aarch64-apple-darwin.tar.gz) | Unpack the archive and run `notum editor`. |
| Linux · x86-64 | [Desktop editor and CLI (.tar.gz)](https://github.com/robertpitt/notum/releases/latest/download/notum-0.1.7-x86_64-unknown-linux-gnu.tar.gz) | Unpack the archive and run `notum editor`. |

New workspaces open the [handbook](docs/documentation.notum). Select **?** on desktop, web, Android, iPhone or iPad to open it alongside your work. If the handbook is already open, **?** returns to that tab with your edits intact. [Kitchen Sync](examples/kitchen-sync.notum) is available from the examples menu.

You can also build the [Android](apps/android/README.md#run) and [iOS](apps/ios/README.md) prototypes for ARM64.

> [!NOTE]
> **Notum 0.1 is a work in progress.** The language and page layout may change between builds. [Report a problem](https://github.com/robertpitt/notum/issues) with a small example of what you tried.

## Features

✅ Yes · ◐ Partial or experimental · ❌ No

The table includes standard packages. The app and live preview rows cover official editors only.

| Feature | Notum | Typst | LaTeX |
|:---|:---:|:---:|:---:|
| Desktop app | ✅ | ❌ | ❌ |
| Web app | ◐ | ✅ | ❌ |
| Mobile app | ◐ | ❌ | ❌ |
| Live preview | ✅ | ✅ | ❌ |
| Fonts | ✅ | ✅ | ✅ |
| OpenType glyph shaping | ✅ | ✅ | ✅ <sup>(via [fontspec](https://ctan.org/pkg/fontspec))</sup> |
| Unicode input | ✅ | ✅ | ✅ |
| Maths | ✅ | ✅ | ✅ |
| Citations | ✅ | ✅ | ✅ |
| Markdown input | ✅ | ✅ <sup>(via [cmarker](https://typst.app/universe/package/cmarker/))</sup> | ✅ <sup>(via [markdown](https://ctan.org/pkg/markdown))</sup> |
| Graphs | ✅ | ✅ <sup>(via [diagraph](https://typst.app/universe/package/diagraph/))</sup> | ✅ <sup>(via [TikZ](https://tikz.dev/gd-usage-tikz))</sup> |
| Charts | ✅ | ✅ <sup>(via [Lilaq](https://typst.app/universe/package/lilaq/))</sup> | ✅ <sup>(via [PGFPlots](https://ctan.org/pkg/pgfplots))</sup> |
| Plots | ✅ | ✅ <sup>(via [Lilaq](https://typst.app/universe/package/lilaq/))</sup> | ✅ <sup>(via [PGFPlots](https://ctan.org/pkg/pgfplots))</sup> |
| Drawings | ✅ | ✅ | ✅ <sup>(via [TikZ](https://ctan.org/pkg/pgf))</sup> |
| PDF export | ✅ | ✅ | ✅ |
| SVG and PNG export | ✅ | ✅ | ❌ |
| [LaTeX export](#export-a-latex-submission) | ✅ `.tex` or `.zip` | ❌ | Native source |
| HTML export | ✅ | ◐ | ✅ <sup>(via [lwarp](https://ctan.org/pkg/lwarp))</sup> |

<details>
<summary>Feature notes and third-party options</summary>

- **Apps.** Notum runs on Windows, macOS and Linux. The [web editor](https://robertpitt.github.io/notum/) is experimental and the [Android](apps/android/README.md) and [iOS](apps/ios/README.md) apps are prototypes. Typst provides a [web editor with live preview](https://typst.app/docs/web-app/).
- **Third-party editors.** For Typst, options include [Tinymist for VS Code](https://marketplace.visualstudio.com/items?itemName=myriad-dreamin.tinymist) and [Typtic](https://play.google.com/store/apps/details?id=verbosus.typtic). For LaTeX, examples include [TeXstudio](https://www.texstudio.org/), [Overleaf](https://www.overleaf.com/) and [VerbTeX](https://play.google.com/store/apps/details?id=verbosus.verbtex).
- **Typography.** Notum ships with [11 font faces](crates/notum-fonts/assets/), including Arabic and Simplified Chinese fallbacks. All three accept UTF-8 input. Glyph coverage depends on the fonts. The fontspec package requires XeLaTeX or LuaLaTeX.
- **Markdown.** Notum opens Markdown files directly. The Typst and LaTeX packages let you include Markdown in a document. The [Typst web app](https://typst.app/pricing/) can also convert Markdown to Typst.
- **Graphics.** Notum lays out networks automatically, turns tables into [charts](.github/images/kitchen-sync-12.png) and [plots functions](examples/waves.pdf). LaTeX includes [basic drawing tools](https://www.overleaf.com/learn/latex/Picture_environment). TikZ adds more drawing options and uses LuaTeX for automatic graph layout.
- **Export.** Notum exports editable LaTeX source or a ZIP project with figures and references. Typst’s [export formats](https://typst.app/docs/web-app/export-and-preview/) include PDF, SVG, PNG and [experimental HTML](https://typst.app/docs/reference/html/). LaTeX users can convert PDFs to SVG or PNG with a separate tool such as [pdftocairo](https://manpages.debian.org/testing/poppler-utils/pdftocairo.1.en.html).

</details>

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
notum pdf examples/kitchen-sync.notum
```

Open `build/pdf/kitchen-sync.pdf` and use the links on page one to jump to a topic.

| Task | Command |
|---|---|
| Check the document and page layout | `notum check examples/kitchen-sync.notum` |
| Preview page 12 as a PNG | `notum preview examples/kitchen-sync.notum --page 12` |
| Export a web page | `notum html examples/kitchen-sync.notum` |
| Export an editable LaTeX project | `notum latex examples/kitchen-sync.notum --zip` |
| Show command-line help | `notum --help` |

To export several formats at once, run `notum build examples/kitchen-sync.notum --format pdf,html,svg,png`. The files go in `build/kitchen-sync/`.

### Export a LaTeX submission

Choose **Export LaTeX project (.zip)** in the desktop or web editor to get `main.tex` with its figures, references and any required fallback fonts. Equations, tables and citations stay editable. For a single file, choose **Export LaTeX source (.tex)**.

Try the [sample paper](apps/cli/tests/fixtures/latex-journal.notum) with the IEEE template. This creates `build/ieee/latex-journal.zip` without installing TeX.

```sh
notum latex apps/cli/tests/fixtures/latex-journal.notum --template ieee --zip --out build/ieee
```

Use **Export → Configure LaTeX export** to choose a template, bibliography style, language or engine. Run `notum latex --help` for the command-line options.

<details>
<summary>Templates and submission checks</summary>

- **Templates.** Choose `article`, `report`, `book` or `thesis`, or use a publisher template such as `ieee`, `acm`, `springer`, `elsevier`, `lncs` or `revtex`. Use `--split` to put chapters in separate files.
- **Anonymous review.** Run `notum latex paper.notum --anonymous --zip` to omit generated author and venue details. Review the text, citations, figures and template files for identifying information. Other export formats retain author details.
- **Compilation.** With a local TeX installation, run `notum check paper.notum --target latex --template acm --compile --engine xelatex` to catch missing glyphs and unresolved references. Compile the final ZIP and check page limits, equations and wide tables before submitting.

</details>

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
notum build supper.notum --format pdf,html
```

Both files land in `build/supper/`. Already have a Markdown file? Open it with `notum editor notes.md`.

<details>
<summary>Running from a source checkout?</summary>

Install Rust through rustup and the native build tools for your platform. Add the repository root to your `PATH` for this shell, then run `notum editor`. The first run fetches dependencies and builds the editor. The [workspace workflow](.github/workflows/workspace.yml) lists the Linux build dependencies.

See the setup guides for [web](apps/editor/web/README.md), [Android](apps/android/README.md) and [iPhone or iPad](apps/ios/README.md).

</details>

[Read the documentation source](docs/documentation.notum) · [Read the v0.1 language specification](docs/language.notum) · [Explore the examples](examples/) · [View releases and checksums](https://github.com/robertpitt/notum/releases)
