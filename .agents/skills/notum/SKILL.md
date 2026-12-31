---
name: notum
description: Install or locate the Notum CLI, write and edit .notum manuscripts, diagnose typesetting problems, and render PDF, HTML, SVG, PNG or LaTeX. Use for Notum requests, including turning notes, Markdown or data into an editable Notum document and a checked export.
---

# Notum

## Find a working CLI

Run `notum --version` and `notum build --help`. In a trusted Notum checkout prefer the matching `./notum` launcher on Unix or build with `cargo build --release --locked -p notum-cli` and use `target/release/notum` (`.exe` on Windows). The launcher may need Cargo dependencies on first use. In an extracted desktop archive use the executable beside `fonts/`.

If the CLI is missing and installation is permitted, use the official [Unix installer](https://raw.githubusercontent.com/robertpitt/notum/main/install.sh) or [Windows installer](https://raw.githubusercontent.com/robertpitt/notum/main/install.ps1). Prefer a fresh workspace-local directory for a one-off render. Review the script before executing it. Set `NOTUM_PREFIX` for the installer process to avoid changing PATH or shell profiles.

On Apple Silicon or glibc Linux (x64 or ARM64), from the workspace root:

```sh
mkdir -p build
curl -fsSL https://raw.githubusercontent.com/robertpitt/notum/main/install.sh -o build/install-notum.sh
# After inspecting the download
NOTUM_PREFIX="$PWD/build/notum-tools" sh build/install-notum.sh
build/notum-tools/bin/notum --version
```

On Windows x64 or ARM64, download `install.ps1` to a fresh working directory. In a separate PowerShell process set `$env:NOTUM_PREFIX = Join-Path $PWD 'build/notum-tools'`, run the reviewed installer, then use `build/notum-tools/bin/notum.cmd`.

The installer detects the platform, downloads the latest desktop release and checks SHA-256 before extraction. Stop on a checksum mismatch. For a pinned version use [Notum releases](https://github.com/robertpitt/notum/releases), verify the adjacent checksum and extract the complete desktop archive. Keep the fonts and editor beside the CLI.

Use the resolved command in place of `notum` below. Confirm the version. The compiler works offline once installed.

## Write the manuscript

Keep the editable UTF-8 source outside the export directory. For a new report copy [assets/brief.notum](assets/brief.notum) into the workspace and replace the illustrative content, including captions, data and alternative text. Remove unused sections. For a simple note start with `@title { Title }`, a blank line, `# Heading` and prose. Use `$x^2$` inline or `@equation { x^2 + y^2 = z^2 }` for display maths.

- Preserve user wording, numbers, citations and labels when typesetting. Use project-relative files beneath the manuscript directory. Share one `@data` block between related tables and charts.
- To render an existing Markdown file directly keep its extension. Notum commands inside Markdown are literal. Create a separate `.notum` source when native layout or charts are needed.
- Check command signatures in the matching `language.notum` beside the packaged binary or [docs/language.notum](https://github.com/robertpitt/notum/blob/main/docs/language.notum) in the repository. Search `examples/kitchen-sync.notum` for worked examples. Keep output options on the command line.

## Validate, inspect and deliver

For an example named `brief.notum` use fresh output directories.

```sh
notum validate brief.notum --lint --json
notum build brief.notum --format pdf,html --out build/brief-final
notum preview brief.notum --page 1 --format png --out build/brief-proof
```

1. Check the exit status, `ok`, `diagnostics` and `pages`. Resolve errors and inspect warnings, especially overflow and missing assets. Source spans are half-open UTF-8 byte offsets. Revalidate after edits.
2. Choose the requested formats. Default to PDF when no output is specified. For a full visual review build PNG pages in a separate proof directory. Inspect page breaks, table widths, equations and captions, and check the actual PDF or HTML when possible. Rebuild after fixes. Use `--replace` only for your own unmodified generated set, since omitted formats disappear.
3. Verify the files exist and contain the intended material. Return links to the rendered deliverables and editable source with any dependencies. Keep all numbered SVG pages together for cross-page links. State any checks you could not perform. Never present an older build as the result of a failed render.
