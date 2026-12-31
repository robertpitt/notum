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
  <a href="#use-notum-with-an-ai-agent">Install the AI skill</a> ·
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

## Install Notum

Install the latest CLI and desktop editor for your account. Run the same command again to update.

**macOS and Linux** (Apple Silicon or glibc Linux on x64 and ARM64)

```sh
curl -fsSL https://raw.githubusercontent.com/robertpitt/notum/main/install.sh | sh
```

**Windows PowerShell** (x64 or ARM64)

```powershell
irm https://raw.githubusercontent.com/robertpitt/notum/main/install.ps1 | iex
```

Open a new terminal if prompted, then run `notum mydocument.notum` to create `build/mydocument/mydocument.pdf`.

The installers detect your CPU and verify the [latest release](https://github.com/robertpitt/notum/releases/latest) against its SHA-256 before switching versions. Review the [shell script](install.sh) or [PowerShell script](install.ps1) before running. The default installation adds `~/.local/bin` to your shell profile if needed (Bash, Zsh or sh), or `%LOCALAPPDATA%\Notum\bin` to your Windows user PATH. Set `NOTUM_PREFIX` to an absolute directory for an isolated installation without PATH changes.

**Make a first PDF** by saving the following as `hello.notum`.

```notum
@title { Hello, Notum }

# First page

This document contains **bold text** and a formula, $a^2 + b^2 = c^2$.
```

```sh
notum --version
notum validate hello.notum --lint
notum build hello.notum --format pdf,html
```

Open `build/hello/hello.pdf` or `build/hello/hello.html`. With the desktop package, run `notum editor hello.notum` for live preview.

### Document themes

A manuscript starts with the **article** design. To change it, put a line such as `@theme(book)` before the page settings and content.

| Theme | Starting layout |
|---|---|
| `article` | A4, Latin Modern, teal headings |
| `report` | A4, blue headings and striped tables |
| `book` | A5, Pagella, indented paragraphs and warm chapter headings |
| `letter` | A4, left-aligned paragraphs and no page number |
| `slides` | 16:9 landscape, 18 pt body text. Use `@pagebreak` between slides. |

Choose another sheet with `@page`, for example `@page(Letter)` for US correspondence. See [themes and styles](docs/language.notum#L986) for role overrides.

## Update or roll back

If `notum help update` reports an unknown command, rerun the installer once a release with the updater is available. The initial installation uses the release checksum. After that, the installer delegates to `notum update`.

| Command | What it does |
|---|---|
| `notum update --check` | Check the latest signed release without installing it. |
| `notum update` | Upgrade the CLI and desktop editor together to the latest stable release. |
| `notum update --version X.Y.Z` | Install a specific signed release, including an older one. |
| `notum rollback` | Restore the previous version offline. Run it again to switch back. |

The updater checks the manifest signature and archive checksum, then tests the new package before switching. It keeps one previous version for rollback after a successful update. Restart any open editors to pick up the change. Document builds never check for updates.

## Use Notum with an AI agent

The [Notum agent skill](.agents/skills/notum/SKILL.md) helps Codex, Claude Code and other compatible agents write editable manuscripts and check the rendered pages. It includes an offline [writing guide](.agents/skills/notum/references/syntax.md), [command schema](.agents/skills/notum/references/schema.md), [grammar](.agents/skills/notum/references/grammar.md) and [examples for article, report, book, letter and slides](.agents/skills/notum/references/themes.md). No MCP server is required.

**Install in your project** with Node.js and choose your agent when prompted.

```sh
npx skills add robertpitt/notum --skill notum
```

Add `-g` to install for your user account across projects. To select one agent directly, add `-a codex` or `-a claude-code`. Agents that discover `.agents/skills/` can use this checkout directly.

**Install without Node.js** by copying the entire [notum folder](.agents/skills/notum) into `~/.agents/skills/` for Codex or `~/.claude/skills/` for Claude Code. You can also extract `notum-skill.zip` from [a release](https://github.com/robertpitt/notum/releases) after verifying its adjacent SHA-256 checksum, or copy `skills/notum` from the desktop archive. Release bundles match their release version. The GitHub command above gets the latest skill on main.

**Render documents** with the [Notum CLI](#install-notum) version 0.1.11 or newer. The CLI is a separate install. Once installed, rendering works offline. The optional [Python 3.9+ helper](.agents/skills/notum/references/workflow.md) can locate or install the CLI, copy a starter and return JSON diagnostics, page dimensions, headings and output paths. For a project installation under `.agents/skills/`, check setup with this command.

```sh
python3 .agents/skills/notum/scripts/notum.py setup
```

Start a new agent session and try a request like this.

> Use Notum to turn these library signups into a one-page report with a chart and table. Monday had 9, Tuesday 14 and Wednesday 13. Check the layout and give me the PDF and editable .notum file.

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
