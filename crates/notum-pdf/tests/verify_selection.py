"""Compare multilingual selection and search without opening a window.

Run from the workspace root with Python 3, PyMuPDF and Poppler installed.
On macOS this also compiles selection.swift with the active Swift toolchain.
Each case uses a separate PDF to isolate selection from neighbouring lines.
"""

import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

import fitz


ROOT = Path(__file__).resolve().parents[3]
ARTICLE = ROOT / "examples/kitchen-sync.notum"
# Case, language, source text, search term, scope of the replacement text.
CASES = [
    ("punctuation", "ar", "الطبق (A-17) جاهز، انتظر 12 دقيقة؟", "الطبق", "line"),
    ("diacritics", "ar", "شُكْرًا لَكُمْ.", "شُكْرًا", "line"),
    ("mixed", "en", "Ticket 12 says مرحبا and then waits.", "مرحبا", "word"),
    ("chinese", "zh-Hans", "四分钟后再开始准备沙拉。", "准备", None),
]
EXTRA = ("hebrew", "he", "שלום עולם", "שלום", "line")


def command(*args):
    return subprocess.check_output(args, text=True)


def apple_reader(folder):
    if sys.platform != "darwin" or not shutil.which("swiftc"):
        print("PDFKit skipped. Requires macOS and swiftc.")
        return None
    binary = folder / "selection"
    subprocess.run(
        [
            "swiftc",
            "-module-cache-path",
            ROOT / "target/pdfkit-module-cache",
            Path(__file__).with_name("selection.swift"),
            "-o",
            binary,
        ],
        check=True,
    )
    return binary


def logical_poppler(path):
    # This adapts Poppler's explicit RTL embeddings for this small corpus.
    # A complete Unicode bidi algorithm is needed for general documents.
    raw = command("pdftotext", "-raw", path, "-")
    return re.sub(r"\u202b(.*?)\u202c", lambda m: m[1][::-1], raw)


def verify(name, path, text, word, replacement, apple, verbose):
    if text not in logical_poppler(path):
        raise AssertionError(f"{name}: logical Poppler text missing")
    with fitz.open(path) as pdf:
        if replacement:
            logical = text if replacement == "line" else word
            encoded = (
                b"/ActualText <FEFF"
                + logical.encode("utf-16-be").hex().upper().encode()
                + b">"
            )
            page = next((p for p in pdf if encoded in p.read_contents()), None)
            if page is None:
                raise AssertionError(f"{name}: expected PDF ActualText missing")
        else:
            page = pdf[0]
        results = {
            "MuPDF": {
                "selection": page.get_textbox(page.rect),
                "wordHits": [page.get_textbox(rect) for rect in page.search_for(word)],
                "phraseHits": [
                    page.get_textbox(rect) for rect in page.search_for(text)
                ],
            }
        }
        if apple:
            results["PDFKit"] = json.loads(
                command(apple, path, str(page.number), word, text)
            )
    differences = []
    for reader, result in results.items():
        selected = text in result["selection"]
        # A MuPDF search may return several rectangles for a single match.
        # Count a match only if the region really selects the source text.
        matched_word = word in result["wordHits"]
        matched_phrase = text in result["phraseHits"]
        print(
            f"{name:<13} {reader:7}  exact selection={str(selected):5}  "
            f"exact word hit={str(matched_word):5}  exact phrase hit={matched_phrase}"
        )
        if verbose:
            print(json.dumps(result, ensure_ascii=False))
        if name == "chinese" and reader == "MuPDF" and not selected:
            raise AssertionError("MuPDF lost the standalone Chinese sentence")
        if not (selected and matched_word and matched_phrase):
            differences.append(f"{name}/{reader}")
    return differences


def run():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path, help="Path to the compiled Notum executable")
    parser.add_argument(
        "pdf", type=Path, help="Kitchen Sync PDF from the current source"
    )
    parser.add_argument(
        "--hebrew-font", type=Path, help="Optional licensed local Hebrew TrueType file"
    )
    parser.add_argument(
        "--verbose",
        action="store_true",
        help="Print exact page text and matched strings",
    )
    parser.add_argument(
        "--strict", action="store_true", help="Fail on any selection or search mismatch"
    )
    options = parser.parse_args()
    handover = re.search(
        r'@paragraph\([^)]*\blang:\s*(?:"ar"|ar)\s*(?:,[^)]*)?\)\s*\{([^}]+)\}',
        ARTICLE.read_text(),
    )
    if not handover:
        raise AssertionError("Kitchen Sync Arabic handover is missing")
    text = " ".join(handover[1].split())
    print("MuPDF", fitz.VersionBind, "on", sys.platform)
    env = os.environ.copy()
    for key in ["NOTUM_FONT_DIR", "NOTUM_FALLBACK_FONTS"]:
        env.pop(key, None)
    target = ROOT / "target"
    target.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=target) as tmp:
        folder = Path(tmp)
        apple = apple_reader(folder)
        differences = verify(
            "handover",
            options.pdf,
            text,
            text.split()[0],
            "line",
            apple,
            options.verbose,
        )
        for name, lang, sample, word, replacement in [*CASES, EXTRA]:
            source = folder / f"{name}.notum"
            source.write_text(f'@page(A4)\n@paragraph(lang: "{lang}") {{ {sample} }}\n')
            args = [options.cli.resolve(), "pdf", source, "--out", folder]
            if name == "hebrew":
                unsupported = subprocess.run(
                    args, capture_output=True, text=True, env=env
                )
                if (
                    unsupported.returncode == 0
                    or "missing glyph" not in unsupported.stderr
                ):
                    raise AssertionError(
                        "expected a missing-glyph diagnostic for unbundled Hebrew"
                    )
                print("Bundled fonts rejected Hebrew with a missing-glyph diagnostic.")
                if not options.hebrew_font:
                    continue
                env["NOTUM_FALLBACK_FONTS"] = str(options.hebrew_font.resolve())
            subprocess.run(args, check=True, env=env, stdout=subprocess.DEVNULL)
            differences.extend(
                verify(
                    name,
                    folder / f"{name}.pdf",
                    sample,
                    word,
                    replacement,
                    apple,
                    options.verbose,
                )
            )
        print(
            "Logical Poppler and encoded replacement checks passed. Reader selection discrepancies are reported above."
        )
        if options.strict and differences:
            raise SystemExit("Selection mismatches in " + ", ".join(differences))


if __name__ == "__main__":
    run()
