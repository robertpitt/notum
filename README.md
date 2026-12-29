<h1 align="center">Notum</h1>

<p align="center">
  Notum is an offline alternative to LaTeX for typesetting papers, with live preview and export to PDF, HTML, SVG and PNG.
</p>

<p align="center">
  macOS • Windows • Linux • Web • Android • iOS
</p>

<p align="center">
  <a href="https://robertpitt.github.io/notum/"><strong>Try now</strong></a> ·
  <a href="https://github.com/robertpitt/notum/releases">Downloads</a> ·
  <a href="#watch-notum-in-action">Watch the demos</a> ·
  <a href="#features">Features</a>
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

## Try Notum

**[Open the web editor](https://robertpitt.github.io/notum/)** and drop in a `.notum` file or choose **Open**. Choose **Read** for the typeset pages or **Split** to edit alongside the preview. **Download** saves a copy.

On a Chromebook, install Notum from Chrome, then choose **Open with → Notum** in Files where available. Use **Save project offline** to keep a project on that device. [Web app guide](apps/editor/web/README.md)

[Download the desktop editor and CLI](https://github.com/robertpitt/notum/releases) for macOS, Windows or Linux. Follow the [desktop setup guide](apps/editor/packaging/INSTALL.md) to open manuscripts by double-clicking them.

## Features

| Feature | Notum | Typst | LaTeX |
|:---|:---:|:---:|:---:|
| Desktop app | Yes | \* | \* |
| Web app | Yes | Yes | \* |
| Mobile app | Yes | \* | \* |
| Live preview | Yes | Yes | \* |
| Fonts | Yes | Yes | Yes |
| OpenType glyph shaping | Yes | Yes | \* |
| Unicode input | Yes | Yes | Yes |
| Maths | Yes | Yes | Yes |
| Citations | Yes | Yes | Yes |
| Markdown input | Yes | \* | \* |
| Graphs | Yes | \* | \* |
| Charts | Yes | \* | \* |
| Plots | Yes | \* | \* |
| Drawings | Yes | Yes | \* |
| PDF export | Yes | Yes | Yes |
| SVG and PNG export | Yes | Yes | \* |
| LaTeX export | Yes | No | Native format |
| HTML export | Yes | Experimental | \* |

\* Supported through a third-party app, package or extension.

<details>
<summary>Platform support and third-party tools</summary>

- **Notum** includes a native desktop editor and a [web editor](https://robertpitt.github.io/notum/). The [Android](apps/android/README.md) and [iOS](apps/ios/README.md) apps are prototypes.
- **Editors** for Typst include [Tinymist for VS Code](https://marketplace.visualstudio.com/items?itemName=myriad-dreamin.tinymist) and [Typtic](https://play.google.com/store/apps/details?id=verbosus.typtic). LaTeX users can choose [TeXstudio](https://www.texstudio.org/), [Overleaf](https://www.overleaf.com/) or [VerbTeX](https://play.google.com/store/apps/details?id=verbosus.verbtex).
- **Text and fonts.** Notum opens Markdown files directly. Typst and LaTeX can include Markdown with [cmarker](https://typst.app/universe/package/cmarker/) and [markdown](https://ctan.org/pkg/markdown) respectively. [fontspec](https://ctan.org/pkg/fontspec) provides OpenType support in XeLaTeX and LuaLaTeX.
- **Graphics.** Typst has [diagraph](https://typst.app/universe/package/diagraph/) and [Lilaq](https://typst.app/universe/package/lilaq/). LaTeX has basic drawing tools, with [TikZ](https://ctan.org/pkg/pgf) for diagrams and [PGFPlots](https://ctan.org/pkg/pgfplots) for plots and charts.
- **Export.** Typst supports [experimental HTML](https://typst.app/docs/reference/html/). LaTeX users can create HTML with [lwarp](https://ctan.org/pkg/lwarp) and convert PDFs to SVG or PNG with [pdftocairo](https://manpages.debian.org/testing/poppler-utils/pdftocairo.1.en.html).

</details>

## Performance

Notum exported a **100-page survey to PDF in 58.8 ms**. LaTeX produced the smallest file at **186.5 KiB**.

![Median PDF export time for the 100-page survey. Notum took 58.8 ms, Typst 104.5 ms and LaTeX using Tectonic 732.1 ms.](.github/images/pdf-export.svg)

Median of nine exports on an Apple M2 Max using Notum 0.1.1, Typst 0.15.1 and Tectonic 0.17.0. These measurements include startup and file I/O.

<details>
<summary>Compare all four surveys, PDF sizes and test conditions</summary>

| Survey | Notum (ms) | Typst (ms) | LaTeX (ms) |
|---|---:|---:|---:|
| 1 page | 13.0 | 15.9 | 552.0 |
| 10 pages | 17.7 | 24.7 | 561.6 |
| 10 pages with images | 31.6 | 34.1 | 689.9 |
| 100 pages | 58.8 | 104.5 | 732.1 |

| Survey | Notum (KiB) | Typst (KiB) | LaTeX (KiB) |
|---|---:|---:|---:|
| 1 page | 14.2 | 22.1 | 13.0 |
| 10 pages | 43.4 | 85.1 | 30.1 |
| 10 pages with images | 133.2 | 187.9 | 172.8 |
| 100 pages | 323.2 | 707.9 | 186.5 |

We wrote the survey in each tool’s own language, using Latin Modern, US Letter paper, one-inch margins and explicit page breaks. Each page has a heading, eight paragraphs, a numbered equation and a table. The illustrated version replaces four paragraphs on each page with the same PNG.

After one warm-up per case on macOS, we rotated the order of the tools and started a fresh process for every export. Tectonic used cached resources and one LaTeX pass.

We checked page counts and extracted text. Line breaks and PDF structure can differ. These timings cover command-line exports of this survey. Live preview uses a separate incremental compiler session.

</details>

---

<p align="center">
  <a href="https://robertpitt.github.io/notum/"><strong>Try Notum in your browser →</strong></a><br>
  Choose <strong>New</strong> to start a blank document or <strong>?</strong> to return to the handbook.
</p>
