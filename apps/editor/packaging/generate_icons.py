"""Refresh committed desktop and web artwork with Python 3 and librsvg."""

from pathlib import Path
import struct
import subprocess
import xml.etree.ElementTree as ET

HERE = Path(__file__).resolve().parent
ICONS = HERE / "icons"
DRAWABLE = HERE.parents[1] / "android/platform/android/app/src/main/res/drawable/notum.xml"
ANDROID = "{http://schemas.android.com/apk/res/android}"


def artwork():
    # The Android launcher artwork is the source of truth for the Notum mark.
    paths = ET.parse(DRAWABLE).getroot().findall("path")
    mark = "\n".join(
        f'<path fill="{p.attrib[ANDROID + "fillColor"]}" d="{p.attrib[ANDROID + "pathData"]}"/>'
        for p in paths
    )
    page = f"""<path d="M10 1h19l11 11v32q0 3-3 3H10q-3 0-3-3V4q0-3 3-3Z"
    fill="#fff" stroke="#ADA4D2" stroke-width="1.2"/>
<path d="M29 1v8q0 3 3 3h8Z" fill="#ADA4D2"/>
<g transform="translate(10 13) scale(.56)">
{mark}
</g>"""
    for name, body in [("notum", mark), ("text-x-notum", page)]:
        yield name, f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" width="48" height="48">
{body}
</svg>
"""


def ico(images):
    sizes = (16, 24, 32, 48, 64, 128, 256)
    data = bytearray(struct.pack("<HHH", 0, 1, len(sizes)))
    offset = 6 + 16 * len(sizes)
    for size in sizes:
        # In an ICO directory a zero byte denotes a 256 pixel dimension.
        data.extend(struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32,
                                len(images[size]), offset))
        offset += len(images[size])
    return data + b"".join(images[size] for size in sizes)


def icns(images):
    # PNG-backed variants, including Retina equivalents for each point size.
    tags = {"icp4": 16, "ic11": 32, "icp5": 32, "ic12": 64, "ic07": 128,
            "ic13": 256, "ic08": 256, "ic14": 512, "ic09": 512, "ic10": 1024}
    blocks = bytearray()
    for tag, size in tags.items():
        png = images[size]
        blocks.extend(struct.pack(">4sI", tag.encode(), 8 + len(png)))
        blocks.extend(png)
    return struct.pack(">4sI", b"icns", 8 + len(blocks)) + blocks


def main():
    ICONS.mkdir(exist_ok=True)
    for name, svg in artwork():
        (ICONS / f"{name}.svg").write_text(svg, encoding="utf-8", newline="\n")
        images = {
            size: subprocess.check_output(
                ["rsvg-convert", "--width", str(size), "--height", str(size)], input=svg.encode()
            )
            for size in (16, 24, 32, 48, 64, 128, 192, 256, 512, 1024)
        }
        (ICONS / f"{name}.ico").write_bytes(ico(images))
        (ICONS / f"{name}.icns").write_bytes(icns(images))
        if name == "notum":
            for size in (192, 512):
                (ICONS / f"notum-{size}.png").write_bytes(images[size])


if __name__ == "__main__":
    main()
