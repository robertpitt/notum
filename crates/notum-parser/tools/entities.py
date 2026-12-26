"""Regenerate the HTML named character reference data for inline Markdown."""
from html.entities import html5
from pathlib import Path

data = Path(__file__).resolve().parents[1] / "src/markdown_input/named.in"
with data.open("w", encoding="utf-8", newline="\n") as stream:
    print("&[", file=stream)
    for name in sorted(key[:-1] for key in html5 if key.endswith(";")):
        value = "".join("\\u{%x}" % ord(c) for c in html5[name + ";"])
        print(f'    ("{name}", "{value}"),', file=stream)
    print("]", file=stream)
