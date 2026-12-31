"""Refresh the offline agent references from the published language and theme tables."""

import argparse
import re

from release import ROOT, SKILL

THEMES = {
    "article": "Start here for papers, notes and equations. Omitting the theme also selects article.",
    "report": "Use for findings and data. Change the dataset once, then update the summary, caption and alt text.",
    "book": "Use chapters for long-form prose. Leave blank lines between paragraphs to get the built-in indent.",
    "letter": "Use for correspondence. Put the date, greeting, body and signature in separate paragraphs.",
    "slides": "Use one idea per sheet. Insert a page break between slides and check the rendered page count.",
}

SCHEMA = """# Command schema

Search for the exact command, then look up capitalised groups such as `Text` or `Running`
in the same file. Groups expand in place. A qualified name such as `@draw.line` means
`@line` inside `@draw`. The `@inline` prefix marks commands used in prose, such as
`@ref` and `@link`. Use [grammar.md](grammar.md) for bodies, nesting and special forms.

Read positional fields from left to right, then supply named fields in any order.
Each field can be supplied once. A dash means no fields. Omit unused parentheses.
Bounds include both endpoints. Switches take `on`, `off`, `true` or `false`.
Labels must be unique. Reserve the prefixes `bib-`, `math-`, `f0-`, `f1-` and `f2-`.

## Common field types

| Type | How to supply it |
| --- | --- |
| StyleList | A style name or a list of 1–32 names. Later styles take precedence. Explicit fields win. |
| PaperSize | A named sheet such as `A4` or `Letter`. See the paper tables in the grammar. For a custom size set both width and height. |
| Font family | Set `font` and `math_font` independently. The built-ins are `latin-modern` and `pagella`. |
| Color, Ink | Use a quoted RGB value like `"#174AA1"` or ink, gray, teal, blue, orange, gold, purple, red, white or black. Each has a light- variant. Ink also accepts `none`. |
| Opacity, Stroke | Opacity is 0–1. Use a positive absolute stroke width up to 64 pt. |
| BoxWidth | A percentage, a positive fractional share such as `2fr`, `auto` or `fill`. |
| TrackWidths | A list such as `[40%, 1fr, 2fr]`. Reserve gaps before percentages and distribute the rest by share. Percentages alone must total 100%. |
| TableWidths | Track sizes or positive physical lengths, one per column. |
| AlignmentList | One of `left`, `center`, `right` or `decimal` per column, for example `[left, decimal]`. |
"""

GRAMMAR = """# Syntax and grammar reference

Start with `document` under Document structure. Quoted tokens match literally.
Read *descriptions* in productions as lexical conditions. Names are case sensitive.
Use [schema.md](schema.md) to expand argument lists and [syntax.md](syntax.md) for examples.
The final sections cover math names, libraries, operators and file limits.
"""


def table(rows):
    header, *body = [line.strip().split(" | ") for line in rows.splitlines()]
    lines = [" | ".join(header), " | ".join(["---"] * len(header))]
    for row in body:
        if len(row) != len(header):
            raise ValueError(row)
        cells = []
        for value in row:
            value = value.strip().removeprefix("**").removesuffix("**")
            value = re.sub(r"\\+([*@$])", r"\1", value)
            fence = "``" if "`" in value else "`"
            cells.append(f"{fence}{value}{fence}")
        lines.append(" | ".join(cells))
    return "\n".join(lines)


def language():
    spec = (ROOT / "docs/language.notum").read_text(encoding="utf-8")
    docs = {"schema": [SCHEMA.rstrip()], "grammar": [GRAMMAR.rstrip()]}
    sections = re.split(r"^#{1,2} (.*?) \{#[\w-]+\}$", spec, flags=re.M)
    for title, section in zip(sections[1::2], sections[2::2]):
        seen = set()
        for kind, rows in re.findall(
            r"^@table\(style: (\w+)[^)]*\) \{\n(.*?)\n\}", section, re.M | re.S
        ):
            key = (
                "schema"
                if kind == "signatures" or rows.strip().startswith(("Signature |", "Type |", "Unit |"))
                else "grammar"
            )
            if key not in seen:
                docs[key].append(f"## {title}")
                seen.add(key)
            docs[key].append(table(rows))
    return {key: "\n\n".join(parts) for key, parts in docs.items()}


def examples(skill):
    handbook = (ROOT / "docs/documentation.notum").read_text(encoding="utf-8")
    parts = [
        "# Built-in themes and starter documents",
        "Sizes are in points, shown as type size / baseline spacing. Use one theme per manuscript.",
    ]
    for rows in re.findall(r"^@table\(style: themeComparison\) \{\n(.*?)\n\}", handbook, re.M | re.S):
        parts.append(table(rows))
    for theme, advice in THEMES.items():
        path = f"assets/{theme}.notum"
        source = (skill / path).read_text(encoding="utf-8").rstrip()
        parts.extend(
            [f"## {theme}", f"{advice} [Copy the starter](../{path}).", f"```notum\n{source}\n```"]
        )
    return "\n\n".join(parts)


def sync(skill, write=False):
    resources = {f"references/{key}.md": value + "\n" for key, value in language().items()}
    resources["references/themes.md"] = examples(skill) + "\n"
    for installer in ("install.sh", "install.ps1"):
        resources[f"scripts/{installer}"] = (ROOT / installer).read_text(encoding="utf-8")
    for name, content in resources.items():
        path = skill / name
        if write:
            path.write_text(content, encoding="utf-8")
        elif not path.is_file() or path.read_text(encoding="utf-8") != content:
            raise SystemExit(f"Stale {name}. Run python3 apps/cli/tools/skill_reference.py --write")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--write", action="store_true")
    sync(SKILL, parser.parse_args().write)
