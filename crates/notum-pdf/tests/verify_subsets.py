"""Compare complete-font and subset PDFs rendered from identical page SVGs.

Usage: python3 verify_subsets.py ORIGINAL.pdf SUBSET.pdf [--pdfkit COMPILED_SELECTION_SWIFT]
Needs PyMuPDF, pdftoppm and pdftotext. The text comparisons check preservation
against the control. Run verify_readers.py separately to test manuscript text.
"""
import argparse
import json
import re
from pathlib import Path
from subprocess import check_output

import fitz


def drawing(page):
    # Identity-H uses two-byte CIDs. Alternate spellings can select another
    # bank of the same font. Keep all coordinates, sizes and other operators.
    data = re.sub(rb"Tm <(?:[A-F0-9]{2}){1,2}> Tj", b"Tm <> Tj", page.read_contents())
    # Grouped runs keep their TJ spacing adjustments and string boundaries.
    data = re.sub(
        rb"\[<[0-9A-F]+>(?:-?[0-9.]+<[0-9A-F]+>)*\]TJ",
        lambda group: re.sub(rb"<[0-9A-F]+>", b"<>", group[0]),
        data,
    )
    return re.sub(rb"(/F[0-9]+_)[0-9]+( [0-9.]+ Tf)", rb"\1x\2", data)


def verify(before, after, pdfkit=None):
    sizes = [Path(path).stat().st_size for path in (before, after)]
    print(f"{sizes[0]:,} -> {sizes[1]:,} bytes ({1 - sizes[1] / sizes[0]:.2%} smaller)")
    assert sizes[1] < sizes[0]
    original, subset = fitz.open(before), fitz.open(after)
    assert len(original) == len(subset) > 0

    def text(path):
        return check_output(["pdftotext", "-raw", path, "-"])

    assert text(before) == text(after), "Poppler extraction changed"
    for i, (old, new) in enumerate(zip(original, subset), 1):
        assert old.get_text() == new.get_text(), f"MuPDF extraction changed on page {i}"
        assert drawing(old) == drawing(new), f"Page {i} drawing instructions changed"
        if pdfkit:
            words = old.get_text().split()
            word = next((w for w in words if w.isalpha()), "Notum")
            phrase = " ".join(words[:3]) or word

            def selection(path):
                return json.loads(check_output([pdfkit, path, str(i - 1), word, phrase]))

            assert selection(before) == selection(after), f"PDFKit selection or search changed on page {i}"
        for dpi in (96, 192):
            def ppm(path):
                return check_output(["pdftoppm", "-f", str(i), "-l", str(i), "-r", str(dpi), path])

            assert old.get_pixmap(dpi=dpi).samples == new.get_pixmap(dpi=dpi).samples, (
                f"MuPDF raster changed on page {i} at {dpi} dpi"
            )
            raster = ppm(before)
            assert raster.startswith(b"P6"), "expected binary PPM from pdftoppm"
            assert raster == ppm(after), f"Poppler raster changed on page {i} at {dpi} dpi"
        print(f"Page {i} preserved text, drawing geometry and both 96/192 dpi rasters")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before")
    parser.add_argument("after")
    parser.add_argument("--pdfkit", help="Path to the compiled selection.swift helper on macOS")
    verify(**vars(parser.parse_args()))
