"""Optional visual check. Run after the Rust V04 proof test, passing its output directory."""
from pathlib import Path
from subprocess import run
import sys

import fitz
from PIL import Image, ImageOps

CASES = [
    ("trig", r"\sin^2 \theta + \cos^2 \theta = 1", "sin^2 theta + cos^2 theta = 1"),
    ("gamma", r"\Gamma(\alpha+1) = \alpha\Gamma(\alpha)", "Gamma(alpha+1) = alpha Gamma(alpha)"),
    ("logarithm", r"\log_{2} x \geq \ln x", "log_2 x >= ln x"),
    ("condition", r"\begin{cases}1 & \text{if x is positive}\\0 & \text{otherwise}\end{cases}",
     'cases(1 &"if x is positive", 0 &"otherwise")'),
    ("rank", r"\operatorname{rank}(A) \leq n", 'op("rank")(A) <= n'),
    ("sets", r"x\in A\cap B\Rightarrow x\in B", "x in A inter B => x in B"),
]

LATEX = r"""\documentclass{article}
\usepackage{amsmath,unicode-math}
\setmathfont{latinmodern-math.otf}
\pagestyle{empty}
\setlength{\textwidth}{720bp}
\setlength{\textheight}{420bp}
\setlength{\oddsidemargin}{-1in}
\setlength{\topmargin}{-1in}
\setlength{\headheight}{0pt}
\setlength{\headsep}{0pt}
\begin{document}
\special{papersize=720bp,420bp}
\fontsize{18bp}{21bp}\selectfont
"""

TYPST = """#set page(width: 720pt, height: 420pt, margin: 0pt)
#set text(size: 18pt)
#show math.equation: set text(font: "Latin Modern Math")
"""


def render(page):
    bitmap = page.get_pixmap(dpi=192, colorspace=fitz.csGRAY)
    return Image.frombytes("L", (bitmap.width, bitmap.height), bitmap.samples)


def compare(directory):
    fonts = Path(__file__).resolve().parents[2] / "notum-fonts/assets"
    tex = "\n\\newpage\n".join(
        r"\vspace*{\fill}\noindent\makebox[\textwidth]{\(\displaystyle "
        + expression + r"\)}\par\vspace*{\fill}" for _, expression, _ in CASES
    )
    typ = "\n#pagebreak()\n".join(
        f"#align(center + horizon)[$ {expression} $]" for _, _, expression in CASES
    )
    (directory / "control.tex").write_text(LATEX + tex + "\n\\end{document}\n")
    (directory / "control.typ").write_text(TYPST + typ)
    run(["tectonic", "--only-cached", "control.tex"], cwd=directory, check=True)
    run(["typst", "compile", "--font-path", fonts, "control.typ", "typst.pdf"],
        cwd=directory, check=True)

    sheet = Image.new("L", (3 * 540, len(CASES) * 162), 255)
    with fitz.open(directory / "control.pdf") as latex, fitz.open(directory / "typst.pdf") as typst:
        print("case  Notum  Typst  LaTeX")
        for i, ((name, _, _), typ, tex) in enumerate(zip(CASES, typst, latex, strict=True)):
            with Image.open(directory / f"{name}.png") as png:
                notum = png.convert("L")
            sizes = []
            for j, image in enumerate((notum, render(typ), render(tex))):
                bounds = ImageOps.invert(image).getbbox()
                if not bounds:
                    raise ValueError(f"blank {name}, column {j}")
                ink = image.crop(bounds)
                w, h = ink.size
                sizes.append(f"{w}×{h}")
                if w > 540 or h > 162:
                    raise ValueError(f"{name} exceeds the comparison cell")
                sheet.paste(ink, (j * 540 + (540 - w) // 2, i * 162 + (162 - h) // 2))
            print(name, *sizes)
    sheet.save(directory / "controls.png")


if __name__ == "__main__":
    compare(Path(sys.argv[1]).resolve())
