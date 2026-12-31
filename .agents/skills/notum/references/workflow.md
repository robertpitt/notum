# Tool guide

## Find the compiler

The examples use a shell variable `SKILL` pointing to the directory containing `SKILL.md`. Run commands from the document workspace. On Windows use `py -3` and PowerShell paths such as `"$SKILL\scripts\notum.py"`.

```sh
python3 "$SKILL/scripts/notum.py" setup
```

Setup checks the version and fonts offline. Resolution order is `--cli PATH` before the subcommand, `NOTUM_CLI`, `NOTUM_PREFIX/bin/notum` (Windows uses `notum.cmd`), the enclosing desktop bundle with its fonts, then `notum` on PATH. An explicit selection takes precedence even if it fails. Use trusted executables only. For a trusted source checkout build with `cargo build --locked --release -p notum-cli` and set `NOTUM_CLI` to the absolute path of `target/release/notum` or `notum.exe`.

## Install only when authorised

For an existing desktop archive keep the executable, editor and fonts together. Set `NOTUM_CLI` to its executable. If installation is permitted, review the bundled [Unix](../scripts/install.sh) or [Windows](../scripts/install.ps1) script first. The following command downloads the latest desktop release into a **new** prefix. Set the variable for subsequent commands in this session.

```sh
python3 "$SKILL/scripts/notum.py" setup --install build/notum-tools
export NOTUM_PREFIX="$PWD/build/notum-tools"
```

```powershell
py -3 "$SKILL\scripts\notum.py" setup --install build/notum-tools
$env:NOTUM_PREFIX = Join-Path $PWD 'build/notum-tools'
```

This supports Apple Silicon, glibc Linux x64 or ARM64, and Windows x64 or ARM64. The installer checks SHA-256. Stop on a mismatch. It leaves PATH and shell profiles alone with this prefix. Without Python, set the absolute `NOTUM_PREFIX` first and run `sh "$SKILL/scripts/install.sh"` or `powershell.exe -NoProfile -File "$SKILL\scripts\install.ps1"` with a fresh prefix. Invoke the launcher under its `bin` folder directly. Avoid running an installer over an existing installation. For pinned versions use [official releases](https://github.com/robertpitt/notum/releases) and verify the adjacent checksum. Five built-in themes require 0.1.11 or newer.

## Use the helper

```sh
python3 "$SKILL/scripts/notum.py" init slides talk.notum
python3 "$SKILL/scripts/notum.py" inspect talk.notum --strict
python3 "$SKILL/scripts/notum.py" build talk.notum --format pdf,html,svg --out build/talk-v1
```

- `init` copies one of the [five examples](themes.md) into a new file. Its parent must exist. It needs no compiler.
- `inspect` runs lint and typesetting and reads temporary SVG proofs. `build` adds exports to a fresh directory. Both accept `--strict` to fail on warnings. Keep the input unchanged while they run.
- Each operation emits a JSON object on stdout. Check exit status and `ok`. Setup reports `cli` and `version`. A successful inspection or build reports `pages`, `diagnostics`, `outputs` (absolute file paths) and `layout`. Each page gives `page`, `widthPt`, `heightPt`, visible heading lines and counts of distinct top-level SVG blocks per kind. One block can occur on multiple pages. Counts omit nested content. HTML reflows separately. Check any build `messages`.
- On failure read `diagnostics` or `error`. Validation failures skip rendering. A failure during inspection can leave files on disk. Only deliver outputs from successful runs.

## Use the CLI directly

Copy a starter from `assets/` or write a new file. Substitute the resolved executable for `notum`.

```sh
notum --version
notum fonts
notum validate findings.notum --lint --strict --json
notum build findings.notum --format pdf,html --out build/final
notum preview findings.notum --page 1 --format png --out build/proof
```

Use `pdf` for fixed pages, `html` for a reflowable document, `png` for raster pages, `svg` for linked vector pages and `latex` for editable TeX with companion assets. Run `notum build --help` for profiles and templates. Use `--replace` only on your own unmodified generated set. It removes formats omitted from the new build.

## Recover from diagnostics

- Start with the first error. Check `code`, `message`, `primary.path`, `line`, `column`, `related`, `help` and `fixes` when present. The start and end offsets are half-open UTF-8 bytes in the original revision. Revalidate before applying further spans.
- For unknown fields, look up the parent command and expand the groups in [schema.md](schema.md). Check [grammar.md](grammar.md) for required bodies and allowed children.
- For missing assets check case, relative paths and file type. For broken references verify a unique explicit ID and an exact match. For overflow shorten labels, adjust column widths, split dense content or move a unit to a new page. Keep type readable.
- Verify the intended content, links and page breaks on the final export. For decks check every slide. With a page limit, compare the actual page count and identify where unexpected headings moved.
