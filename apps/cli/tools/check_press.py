"""Inspect digital print proofs of the four reference projects, offline.

Uses pypdf for objects and MuPDF for painted geometry. Run alongside the
independent PDF/X validator. This checks the recorded fixture conditions,
not arbitrary prepress jobs or physical presses.
"""
import argparse
import hashlib
import json
from pathlib import Path
from xml.etree import ElementTree

import fitz
import pypdf
from pypdf import PdfReader

from qualify_publications import digest, require


def profile(stream, components, expected):
    obj = stream.get_object()
    require(obj["/N"] == components, "incorrect colour component count")
    require(hashlib.sha256(obj.get_data()).hexdigest() == expected, "wrong ICC profile")


def colour(ref, expected):
    require(ref[0] == "/ICCBased", "uncalibrated RGB")
    profile(ref[1], 3, expected)


def inspect(path, group, rgb, printer, condition, bleed):
    pdf = PdfReader(path, strict=True)
    catalog = pdf.trailer["/Root"]
    intent, = catalog["/OutputIntents"]
    output = intent.get_object()
    require(output["/S"] == "/GTS_PDFX", "wrong output intent")
    require(output["/OutputConditionIdentifier"] == condition, "wrong printing condition")
    profile(output["/DestOutputProfile"], 4, printer)
    meta = ElementTree.fromstring(catalog["/Metadata"].get_data())
    require(meta.findtext(".//{*}GTS_PDFXVersion") == "PDF/X-4", "missing PDF/X-4 identification")
    require(meta.findtext(".//{*}Trapped") == "False", "unexpected trapping state")
    widths = []
    for page in pdf.pages:
        for key in ("/BleedBox", "/TrimBox", "/MediaBox"):
            require(key in page, "missing explicit " + key)
        require(page.bleedbox == page.mediabox, "unexpected media bounds")
        for edge, trim, sign in zip(page.bleedbox, page.trimbox, (1, 1, -1, -1), strict=True):
            actual = (float(trim) - float(edge)) * sign * 25.4 / 72
            require(abs(actual - bleed) < 0.01, "wrong bleed")
        widths.append(float(page.trimbox.width) * 25.4 / 72)
        colour(page["/Resources"]["/ColorSpace"]["/DefaultRGB"], rgb)
        require(page["/Group"]["/S"] == "/Transparency", "no transparency group")
        colour(page["/Group"]["/CS"], rgb)
        states = page["/Resources"].get("/ExtGState", {})
        for state in states.values():
            obj = state.get_object()
            for key in ("/OP", "/op"):
                require(key not in obj or not obj[key].value, "unexpected overprint")
    with fitz.open(path) as doc:
        require(all(not page.get_images() for page in doc), "unexpected raster artwork")
        data = dict(pages=len(doc), sha256=digest(path), trim_mm=sorted({round(w, 3) for w in widths}))
        if group == "design":
            require(len(doc) == 4 and all(abs(w - target) < .01 for w, target in
                    zip(widths, (95.6, 191.2, 191.2, 95.6), strict=True)), "fold mismatch")
            paths = [page.get_drawings() for page in doc]
            require(any(abs((p.get("fill_opacity") or 0) - .18) < .001 for p in paths[2]),
                    "lost transparent layer")
            finest = min(p["width"] for ds in paths for p in ds if p["type"] in ("s", "fs"))
            require(finest >= .399, "thinner than the 0.4 pt fixture rule")
            data.update(min_rule_pt=round(finest, 3), opacity=.18, paths=list(map(len, paths)))
    return data


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path, help="one build folder per fixture")
    parser.add_argument("--rgb-icc", type=Path, required=True)
    parser.add_argument("--printer-icc", type=Path, required=True)
    parser.add_argument("--condition", required=True)
    parser.add_argument("--bleed-mm", required=True, type=float)
    args = parser.parse_args()
    rgb, printer = digest(args.rgb_icc), digest(args.printer_icc)
    results = {}
    for group in ("paper", "book", "teaching", "design"):
        path, = (args.folder / group).glob("*.proof.pdf")
        results[group] = inspect(path, group, rgb, printer, args.condition, args.bleed_mm)
    for expected, pin, inset in [("wrong ICC profile", rgb, args.bleed_mm),
                                 ("wrong bleed", printer, args.bleed_mm + 1)]:
        try:
            inspect(path, "design", rgb, pin, args.condition, inset)
        except ValueError as exc:
            require(str(exc) == expected, f"unexpected refusal {exc}")
        else:
            raise RuntimeError(f"did not detect {expected}")
    print(json.dumps(dict(pypdf=pypdf.__version__, mupdf=fitz.VersionBind, rgb=rgb,
                          printer=printer, condition=args.condition, bleed_mm=args.bleed_mm,
                          negative_checks=["wrong ICC profile", "wrong bleed"], proofs=results), indent=2))


if __name__ == "__main__":
    main()
