<h1 align="center">Notum</h1>

<p align="center">
  Notum turns plain text into typeset pages as you write. Use <code>@grid</code> to arrange content in columns, <code>@plot</code> to graph a function and <code>@draw</code> to illustrate an idea.
</p>

<p align="center">
  Our goal is for Notum to run natively on <strong>Mac, Windows, Linux, Android, iOS and the web</strong>.
</p>

<p align="center">
  <a href="#try-notum"><strong>Try Notum</strong></a> ·
  <a href="#watch-notum-in-action">Watch the demos</a> ·
  <a href="#features">Features</a> ·
  <a href="#performance">Performance</a> ·
  <a href="#cli">CLI</a> ·
  <a href="#export-a-latex-submission">LaTeX export</a> ·
  <a href="examples/">Example gallery</a> ·
  <a href="docs/language.notum">Language specification</a>
</p>

![Notum on macOS shows the source beside a unit circle and a graph of sine and cosine. The Android editor shows the same page in Read view.](.github/images/editor.png)

<p align="center">
  <em>From circles to waves</em> on macOS and Android ·
  <a href="examples/waves.notum">View the source</a> ·
  <a href="examples/waves.pdf">Preview the PDF</a>
</p>

## Watch Notum in action

| [![Watch Umbra on YouTube](https://i.ytimg.com/vi/OJL5_CSIi00/maxresdefault.jpg)](https://youtu.be/OJL5_CSIi00) | [![Watch Vortex on YouTube](https://i.ytimg.com/vi/taLT5-PgRkA/maxresdefault.jpg)](https://youtu.be/taLT5-PgRkA) |
|:---:|:---:|
| [**▶ Umbra · 1 min**](https://youtu.be/OJL5_CSIi00) | [**▶ Vortex · 1 min**](https://youtu.be/taLT5-PgRkA) |
| Turn Texas electricity data into charts for a paper on the solar eclipse. | Typeset the Navier–Stokes equations, plot a pulse and draw a vector diagram. |

For sharper text, choose **1080p** or higher under **Settings → Quality** in YouTube.

## Try Notum

**[Open Notum in your browser](https://robertpitt.github.io/notum/)** to read and edit the 39-page [documentation](docs/documentation.notum) without an account. The compiler runs locally using WebAssembly, so your manuscript stays in the browser. Use **Download** to save your changes before you leave.

Download Notum to work offline without installing Rust or TeX.

| Platform | Download | Get started |
|---|---|---|
| Windows x64 | [Desktop editor and CLI (.zip)](https://github.com/robertpitt/notum/releases/latest/download/notum-0.1.6-x86_64-pc-windows-msvc.zip) | Extract the ZIP and open `notum-editor.exe`. Keep the `fonts` folder beside the executables. |
| Windows x64 | [Standalone CLI (.exe)](https://github.com/robertpitt/notum/releases/latest/download/notum-0.1.6-x86_64-pc-windows-msvc.exe) | Rename the file to `notum.exe` and run `.\notum.exe --help` in PowerShell. Fonts are built in. |
| macOS · Apple Silicon | [Desktop editor and CLI (.tar.gz)](https://github.com/robertpitt/notum/releases/latest/download/notum-0.1.6-aarch64-apple-darwin.tar.gz) | Unpack the archive and run `./notum editor` in the extracted folder. |
| Linux · x86-64 | [Desktop editor and CLI (.tar.gz)](https://github.com/robertpitt/notum/releases/latest/download/notum-0.1.6-x86_64-unknown-linux-gnu.tar.gz) | Unpack the archive and run `./notum editor` in the extracted folder. |

The desktop editor opens [Kitchen Sync](examples/kitchen-sync.notum), an editable 24-page guide. **Click the title in the preview** to jump to its source. Change `@title { Kitchen Sync }` to `@title { My Cookbook }` and watch the page update.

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
./notum pdf examples/kitchen-sync.notum
```

Open `build/pdf/kitchen-sync.pdf` and use the links on page one to jump to a topic.

| Task | Command |
|---|---|
| Check the document and page layout | `./notum check examples/kitchen-sync.notum` |
| Preview page 12 as a PNG | `./notum preview examples/kitchen-sync.notum --page 12` |
| Export a web page | `./notum html examples/kitchen-sync.notum` |
| Export an editable LaTeX project | `./notum latex examples/kitchen-sync.notum --zip` |
| Show command-line help | `./notum --help` |

To export the fixed pages and a web page in one pass, run the following command. You’ll find the results in `build/kitchen-sync/`.

```sh
./notum build examples/kitchen-sync.notum --format pdf,html,svg,png
```

### Export a LaTeX submission

If your course or conference requires LaTeX source, you can write in Notum and submit an editable project.

In the desktop or web editor, choose **Export LaTeX project (.zip)** or the IEEE or ACM conference export. The ZIP contains `main.tex` and any figures, cited BibTeX entries and fallback fonts the paper needs. Equations, tables, citations and cross-references remain editable. For a self-contained article you can also choose **Export LaTeX source (.tex)**.

For other formats, choose **Export → Configure LaTeX export**. Search for a template, bibliography style, language or engine, adjust the options, then select **Export now**. The desktop editor can compile before saving. The web editor records your preferred engine in the source for local compilation.

Try the [sample paper](apps/cli/tests/fixtures/latex-journal.notum) from the repository root. These commands check the manuscript and write `build/ieee/latex-journal.zip` without installing TeX.

~~~sh
./notum check apps/cli/tests/fixtures/latex-journal.notum --target latex --template ieee
./notum latex apps/cli/tests/fixtures/latex-journal.notum --template ieee --zip --out build/ieee
~~~

| Choose `--template` | Typical use | Bibliography |
|---|---|---|
| `article` (default) | Coursework and journal drafts | IEEE numeric or APA author–year |
| `report` or `book` | Documents with chapters | IEEE numeric or APA author–year |
| `thesis` | Dissertation with front matter, contents and chapters | Configurable BibTeX or BibLaTeX |
| `ieee` | IEEE conference paper using `IEEEtran` | `IEEEtran` |
| `acm` | ACM conference paper using `acmart` in `sigconf` mode | `ACM-Reference-Format` |
| `springer` | Springer Nature journal using `sn-jnl` | Class-selected |
| `elsevier` | Elsevier journal using `elsarticle` | `elsarticle-num` |
| `lncs` | Lecture Notes in Computer Science using `llncs` | `splncs04` |
| `revtex` | APS manuscript using `revtex4-2` | Class-selected |

Supply keywords and venue details on `@title` and use one `@author` per person. The sample paper also shows how to cite a source in a table note.

```notum
@title(keywords: "measurement, calibration") { Measuring a small sample }
@author(affiliation: "Example University", city: "York", country: "UK",
        email: "research@example.org", corresponding: true) { A. Researcher }
@abstract { We repeat the measurement under two conditions. }
# Results
The difference was −0.4 ± 0.1 μm.
```

For both Notum’s PDF and editable source, run `./notum build paper.notum --format pdf,latex,latex-zip`. The files go in `build/paper/`.

For anonymous review, use `./notum latex paper.notum --anonymous --zip`. This creates `submission.zip` without the generated byline, contact details, venue identifiers, declaration or acknowledgements. Check the prose, self-citations, artwork and any supplied template files for identifying details. **Anonymisation applies only to LaTeX.** Other formats in the same build retain author details.

#### Theses and custom templates

Use `--split` to keep `main.tex` short. It loads `preamble.tex` and numbered files in `chapters/`. Figures and bibliography data have their own folders. You can supply declaration and acknowledgement text with `--declaration` and `--acknowledgements` on the thesis template.

~~~sh
./notum latex thesis.notum --template thesis --split --zip --out build/thesis
./notum latex paper.notum --template springer --template-assets ./journal-files --zip --out build/journal
./notum latex thesis.notum --template ./university --split --zip --out build/university
~~~

Your TeX installation or publisher supplies the class and bibliography styles. For a built-in template, `--template-assets` adds locally supplied class and style files, such as Springer’s `sn-jnl.cls` and `sn-mathphys-num.bst`.

For a university template, put the class, styles and artwork in a dedicated folder with a `main.tex` like this one. Each marker must occupy its own line.

~~~tex
\documentclass{university}
% NOTUM:PREAMBLE
\begin{document}
% NOTUM:TITLE
% NOTUM:ABSTRACT
% NOTUM:BODY
% NOTUM:BIBLIOGRAPHY
\end{document}
~~~

The preamble and body markers are required. Omitted optional sections stay with the body. Export copies supported template files without executing them. Only compile trusted templates and review the files before sharing. To insert a fragment in a document you maintain yourself, run `./notum latex thesis.notum --template report --body-only` and follow the package comments in `build/latex/thesis.tex`.

#### Citations and languages

The standard classes accept `--bibliography bibtex --bib-style plainnat` or `--bibliography biblatex --bib-style authoryear`, for example. BibLaTeX requires Biber. Use a TeX Live engine for that check. Publisher templates use their own styles.

~~~sh
./notum check thesis.notum --target latex --template thesis --split --language en-GB \
  --bibliography biblatex --bib-style authoryear --compile --engine xelatex
~~~

Use `--language` to select language-specific hyphenation where available. The [multilingual example](crates/notum-latex/tests/fixtures/multilingual.notum) includes Greek, Cyrillic, Hebrew, Arabic and a German paragraph. Check text direction and font coverage in the compiled PDF.

#### Equations, statements and figures

Use `split`, `gathered` or `multline` inside `@equation` for a derivation with one reference. Use `@theorem` to name a lemma, proposition, corollary, conjecture, definition, example or algorithm. Algorithms are numbered prose statements.

~~~notum
@theorem(name: "Definition", id: period, title: "Period") {
    The period $T$ is the time taken to complete one cycle.
}
Using @ref(period), we divide the elapsed time by the number of cycles.
@equation(id: estimate) { \begin{split} T &= \frac{15.0}{10} \\ &= 1.50 \end{split} }
~~~

For two-column papers, add `span: all` to a figure, panel or table to request the full text width. Use `float: top`, `float: here` or `float: next` to suggest placement. The publisher class determines the final position.

#### Reuse a paper’s mathematical commands

Run `./notum import-math paper.tex --recover --only Field,vect` to propose a document-local `@math` block with the selected definitions and their dependencies. The importer reads the file offline without running TeX or following includes. Check the diagnostics and compare the proposed meanings with the original paper, then put the block above its first use.

~~~notum
@math {
    @define("Field") { \mathbb{F} }
    @define("vect", args: 1) { \mathbf{#1} }
}
@equation { \vect{x} \in \Field }
~~~

A full LaTeX export keeps supported commands editable. If a publisher class already defines a name, the affected expression uses its expanded form. Conflicting local definitions and body-only exports also use expanded maths.

#### Check before submitting

With a local TeX installation, add `--compile` to test the exported project in a temporary directory. Missing glyphs, unresolved citations or references and compiler errors fail the check. Overflow warnings point back to the manuscript when a source location is available.

~~~sh
./notum check paper.notum --target latex --template acm --compile --engine xelatex
~~~

- Choose `tectonic` (default, requires a populated cache), `pdflatex`, `xelatex` or `lualatex`. For multilingual projects, keep any supplied fonts and licences with the source and use XeLaTeX, LuaLaTeX or Tectonic. Greek, Cyrillic and Hebrew text also use Linux Libertine from the TeX installation.
- `@bibliography(style: apa)` uses `apacite` for APA 6 and falls back to `plainnat` with a warning if the package is unavailable. Conference templates use their own numeric styles.
- Extract the ZIP into a separate folder and compile `main.tex`. The class controls pagination and float placement, so check page limits, wide tables and equations in the resulting PDF. For ACM, supply CCS concepts and replace the marked draft settings with the venue’s publication and rights information.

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

The experimental [ARM64 Android editor](apps/android/README.md) opens and saves self-contained Notum and Markdown documents through Android's system picker. Run `./apps/launch-android.sh` with a connected device after setting up the Android toolchain. The Android, browser and desktop editors compose their interfaces from [the shared GPUI components](crates/notem-ui/README.md).

The [iPhone and iPad prototype](apps/ios/README.md) uses SwiftUI for editing self-contained `.notum` documents and PDFKit for preview. It links the same Rust compiler and PDF writer as the CLI.

For the experimental browser editor, install the Wasm target and the binding generator once, then start the local server.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.131 --locked --root build/wasm-tools
./notum web
```

Open [Notum on localhost](http://127.0.0.1:8080/) in a desktop browser with WebGPU or WebGL2. The documentation opens first and everything runs in the browser. Use **Open** for a self-contained Notum or Markdown file and **Download** to keep a copy of your edits before reloading. The web editor has an Outline sidebar and cannot read neighbouring project files. Use `./notum web --build` to generate just the static files under `build/web/`.

</details>

[Read the documentation source](docs/documentation.notum) · [Read the v0.1 language specification](docs/language.notum) · [Explore the examples](examples/) · [View releases and checksums](https://github.com/robertpitt/notum/releases)
