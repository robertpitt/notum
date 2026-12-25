<h1 align="center">Notum</h1>

<p align="center">
  <strong>Write in plain text. See the finished page as you type.</strong><br>
  An offline editor and command-line typesetter for papers, reports and illustrated guides.
</p>

<p align="center">
  <a href="#try-notum"><strong>Try Notum</strong></a> ·
  <a href="#preview-the-examples">Preview the PDFs</a> ·
  <a href="docs/language.notum">Language specification</a>
</p>

![The Notum editor in Split view with Kitchen Sync source on the left and the typeset page on the right](.github/images/editor.png)

## Try Notum

Download for **[macOS · Apple Silicon](https://github.com/robertpitt/notum/releases/latest/download/notum-0.1.0-aarch64-apple-darwin.tar.gz)** or **[Linux · x86-64](https://github.com/robertpitt/notum/releases/latest/download/notum-0.1.0-x86_64-unknown-linux-gnu.tar.gz)**.
Unpack it and run this in the extracted folder. The fonts and example are included, so you can work offline without installing Rust or TeX.

```sh
./notum editor
```

You’ll see [Kitchen Sync](examples/kitchen-sync.notum), an editable 24-page guide. **Click the title in the preview** to jump to its source. Change `@title { Kitchen Sync }` to `@title { My Cookbook }` and watch the page update.

> [!NOTE]
> **Notum 0.1 is a work in progress.** The language and page layout may change between builds. [Report a problem](https://github.com/robertpitt/notum/issues) with a small example of what you tried.

## Preview the examples

Open any PDF on GitHub to see the finished pages, then follow the source link to see how they were made.

| Preview PDF | Inside | Source |
|---|---|---|
| [**Kitchen Sync**](examples/kitchen-sync.pdf) | A 24-page tour of typography, equations, charts and page layouts | [kitchen-sync.notum](examples/kitchen-sync.notum) |
| [**FOLD**](examples/fold.pdf) | An 8-page pocket journal about the Möbius strip, with two foldouts | [fold.notum](examples/fold.notum) |
| [**Graphics**](examples/graphics.pdf) | 36 pages of scientific diagrams, probability distributions and plots | [graphics.notum](examples/graphics.notum) |

### Inside Kitchen Sync

| [Equations · p. 7](.github/images/kitchen-sync-7.png) | [Charts · p. 12](.github/images/kitchen-sync-12.png) | [Vector drawings · p. 19](.github/images/kitchen-sync-19.png) |
|:---:|:---:|:---:|
| [![Inline maths, numbered equations, matrices and integrals](.github/images/kitchen-sync-7.png)](.github/images/kitchen-sync-7.png) | [![Six charts comparing wait times and kitchen demand](.github/images/kitchen-sync-12.png)](.github/images/kitchen-sync-12.png) | [![Geometric constructions, Bézier curves and kitchen vessels](.github/images/kitchen-sync-19.png)](.github/images/kitchen-sync-19.png) |

To reproduce the Kitchen Sync PDF from the bundled sample, run

```sh
./notum pdf examples/kitchen-sync.notum
```

Open `build/pdf/kitchen-sync.pdf` and use the links on page one to jump to a topic.

## What you can do

- **Start with Markdown** or write a `.notum` manuscript for more control over the page.
- **Edit beside a live preview.** Jump between a paragraph and its source, fold sections and keep the last good preview visible while you fix an error.
- **Lay out a publication.** Set type, margins, columns and page headers. Reuse a design across pages with themes and templates.
- **Write technical documents.** Number equations, cite sources and link to figures, tables and sections by name.
- **Draw from data.** Turn a table into charts, plot functions or connect nodes in a diagram directly in the manuscript.
- **Export for print and the web.** Save a PDF, HTML document or SVG page in the editor. The CLI can also export PNGs and build all four formats in one command.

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

</details>

[Read the v0.1 language specification](docs/language.notum) · [Explore the examples](examples/) · [View releases and checksums](https://github.com/robertpitt/notum/releases)
