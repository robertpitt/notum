"""Offline preparation of the redistributable fallback faces."""
from hashlib import sha256
from pathlib import Path
import sys
from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

assets = Path(__file__).resolve().parents[1] / "assets"
original = Path(sys.argv[1])
sources = {
    "Arabic": "63111b5b2e074dd48cc67692e0a2726d86ee94c1c37fe8598257b7b4e87e869e",
    "Han": "a3041811a78c361b1de50f953c805e0244951c21c5bd412f7232ef0d899af0da",
}
for script, expected in sources.items():
    path = original / (script.lower() + ".ttf")
    if sha256(path.read_bytes()).hexdigest() != expected:
        raise ValueError(f"Unexpected font version in {path}")
    font = TTFont(path, recalcTimestamp=False)
    axes = {a.axisTag: a.defaultValue for a in font["fvar"].axes}
    axes["wght"] = 400
    instantiateVariableFont(font, axes, inplace=True)
    if script == "Han":
        chars = set()
        for c in font.getBestCmap():
            try:
                chr(c).encode("gb2312")
            except UnicodeEncodeError:
                continue
            chars.add(c)
        opts = subset.Options()
        opts.name_IDs = ["*"]
        opts.layout_features = ["*"]
        opts.recalc_timestamp = False
        sub = subset.Subsetter(options=opts)
        sub.populate(unicodes=chars)
        sub.subset(font)
    name = f"Notum {script}"
    for record in font["name"].names:
        label = {1: name, 2: "Regular", 3: name+" Regular", 4: name+" Regular",
                 6: f"Notum{script}-Regular", 16: name, 17: "Regular"}.get(record.nameID)
        if label:
            record.string = label.encode(record.getEncoding())
    font.save(assets / f"Notum{script}-Regular.ttf")
