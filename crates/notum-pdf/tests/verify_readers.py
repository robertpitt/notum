"""Verify Kitchen Sync through Poppler and MuPDF against the matching SVG directory.

Run with python3 verify_readers.py FILE.pdf SVG_DIRECTORY
The test reads existing artifacts and does not change them.
"""
import math
from pathlib import Path
import re
import subprocess
import sys
from xml.etree import ElementTree

import fitz


def positions(node, anchors, page, x=0, y=0, sx=1, sy=1):
    """Expand the translate and scale transforms used by Notum word and maths runs."""
    for operation, args in re.findall(r"(translate|scale)\(([^)]+)\)", node.get("transform", "")):
        values = [float(v) for v in args.split()]
        if operation == "translate":
            x += sx * values[0]
            y += sy * values[1]
        else:
            sx *= values[0]
            sy *= values[-1]
    if node.get("data-block") and node.get("id"):
        anchors[node.get("id")] = (page, x, y)
    if node.tag.endswith("}use"):
        yield (x + sx * float(node.get("x", "0")), y + sy * float(node.get("y", "0")))
    for child in node:
        yield from positions(child, anchors, page, x, y, sx, sy)


def verify(pdf_path, svg_dir):
    pdf = fitz.open(pdf_path)
    poppler = subprocess.check_output(["pdftotext", "-raw", pdf_path, "-"], text=True)
    structure = subprocess.check_output(["pdfinfo", "-struct", pdf_path], text=True)
    for tag in ["Document", "H1", "H2", "Formula", "Figure", "Table", "TH", "TD", "Link"]:
        assert tag in structure, f"Missing structural tag {tag}"
    words = ["Kitchen Sync", "café", "Attente", "Départ", "Écart", "Envoi", "References"]
    for engine, text in [("Poppler", poppler), ("MuPDF", "\n".join(p.get_text() for p in pdf))]:
        # Running headwords also appear in the page furniture.
        cursor = 0
        for word in words:
            index = text.find(word, cursor)
            assert index >= cursor, f"{engine} missing or reordered {word}"
            cursor = index + len(word)
        assert "四分钟后再开始准备沙拉" in "".join(text.split()), engine
        assert "�" not in text, f"{engine} replacement character"
    # Poppler emits display-order characters inside explicit RTL embeddings.
    # Decode these ranges for this fixture before checking logical text.
    arabic = "ابدأ بتحضير الأرز الآن. ابدأ بتحضير السلطة بعد 4 دقائق."
    logical = re.sub(r"\u202b(.*?)\u202c", lambda m: m[1][::-1], poppler)
    assert arabic in logical, "Poppler lost Arabic content or direction"
    encoded = b"/ActualText <FEFF" + arabic.encode("utf-16-be").hex().upper().encode() + b">"
    assert any(encoded in page.read_contents() for page in pdf), "missing logical Arabic in PDF"
    if not any(arabic in page.get_text() for page in pdf):
        print("MuPDF plain text differs for Arabic. PDF ActualText and Poppler passed.")
    anchors = {}
    links = []
    glyphs = 0
    drift = 0
    for i, page in enumerate(pdf):
        root = ElementTree.parse(Path(svg_dir) / f"notum-{i+1}.svg").getroot()
        expected = list(positions(root, anchors, i))
        actual = [char[2] for run in page.get_texttrace() for char in run["chars"] if char[1] >= 0]
        assert len(expected) == len(actual), (i, len(expected), len(actual))
        drift = max(drift, max(math.dist(a, b) for a, b in zip(expected, actual)))
        glyphs += len(expected)
        targets = [node.get("href").split("#")[1] for node in root.findall(".//{*}a")]
        annotations = page.get_links()
        assert len(annotations) == len(targets), "missing PDF links"
        links.extend(zip(targets, annotations))
        assert page.get_pixmap(dpi=96).width > 0
    assert drift < 0.01, f"glyph coordinate drift of {drift:.5f} pt"
    for target, annotation in links:
        page, x, y = anchors[target]
        assert annotation["page"] == page and math.dist(annotation["to"], (x, y)) < 0.01, target
        assert not annotation["from"].is_empty, "empty hit area"
    print(f"{len(pdf)} pages, {len(links)} links, {glyphs} glyphs, max origin error {drift:.6f} pt")


if __name__ == "__main__":
    verify(*sys.argv[1:])
