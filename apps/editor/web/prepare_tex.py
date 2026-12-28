"""Assemble a private offline TeX kit from a supplied engine and matching cache.

No network, global installs or changes to the TeX installation. Use only
trusted local resources with permission for local use. Do not distribute
the resulting kit. See private/docs/verification/browser/README.md.
"""
import argparse
import hashlib
import os
from pathlib import Path
import struct
import subprocess

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
ADAPTER = HERE / "bibtex"
TARGET = "wasm32-unknown-unknown"
ENGINE_SHA = "3a6e2a5e3b48f9719a16a07755095d00211d784c12a812490e307bb65534dd6f"
BIB_SHA = "d7645283f3732e11dd2f8b185de01568e5efeaffd419858dc746bbe821c9e3ef"
MAGIC = b"NOTUMTX1"
MAX_KIT = 96 << 20
SUFFIXES = set("tex tfm sty pfb otf fd def cfg cls vf bst ltx txt enc clo ldf map pat sto rtx tec dat fontspec apc ini".split())


def adapter():
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "build" / "web-bibtex"))
    registry = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry"
    # BibTeX calls only Tectonic's pure Rust bridge. The native C entry
    # points for gzip aren't used and have no implementation in the worker.
    env = os.environ.copy()
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join([
        "--remap-path-prefix=" + str(registry) + "=/registry",
        "--remap-path-prefix=" + str(ROOT) + "=/notum",
        "-Clink-arg=--max-memory=134217728",
        "-Clink-arg=--allow-undefined-file=" + str(ADAPTER / "unused-zlib.txt"),
    ])
    subprocess.run([
        "cargo", "build", "--release", "--offline", "--locked", "--target", TARGET,
        "--manifest-path", ADAPTER / "Cargo.toml", "--target-dir", target,
        "--config", f"target.{TARGET}.tectonic_bridge_core.rustc-link-lib=[]",
        "--config", f"target.{TARGET}.z.rustc-link-lib=[]",
    ], cwd=ROOT, env=env, check=True)
    return target / TARGET / "release" / "notum_web_bibtex.wasm"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--engine", required=True, type=Path, help="pinned API 8 Tectonic Wasm engine")
    parser.add_argument("--packages", required=True, type=Path, help="one flat Tectonic cache directory")
    parser.add_argument("--format", required=True, type=Path, help="matching LaTeX format 33")
    parser.add_argument("--file", action="append", type=Path, default=[], help="approved supplemental class, font or style")
    parser.add_argument("--out", required=True, type=Path, help="new local .notum-tex file")
    args = parser.parse_args()
    if any(args.out.resolve().is_relative_to(ROOT / folder) for folder in ("build/web", "build/pages")):
        parser.error("store this private kit outside the served editor")
    if args.engine.stat().st_size > 8 << 20 or hashlib.sha256(args.engine.read_bytes()).hexdigest() != ENGINE_SHA:
        parser.error("engine digest differs from the reviewed API 8 build")
    files = {"engine.wasm": args.engine, "bibtex.wasm": adapter(), "latex.fmt": args.format}
    for path in [*sorted(args.packages.iterdir()), *args.file]:
        if path.suffix[1:] not in SUFFIXES:
            if path in args.file:
                parser.error(f"unsupported TeX resource {path.name}")
            continue
        if path.name in files:
            parser.error(f"duplicate TeX resource {path.name}")
        files[path.name] = path
    if len(files) > 4096:
        parser.error("too many TeX resources")
    kit = bytearray(MAGIC)
    for name, path in files.items():
        label = name.encode()
        if len(label) > 255 or ":" in name or "\\" in name or path.is_symlink() or not path.is_file():
            parser.error(f"expected a regular file for {name}")
        if path.stat().st_size > 32 << 20:
            parser.error(f"oversized TeX resource {name}")
        data = path.read_bytes()
        if name == "bibtex.wasm" and hashlib.sha256(data).hexdigest() != BIB_SHA:
            parser.error("BibTeX adapter digest mismatch. Use the reviewed Rust toolchain and lockfile.")
        if name == "latex.fmt" and not data.startswith(b"TTNC\0\0\0!"):
            parser.error("expected a Tectonic format 33 file")
        kit.extend(struct.pack("<II", len(label), len(data)))
        kit.extend(label)
        kit.extend(data)
        if len(kit) > MAX_KIT:
            parser.error("kit larger than 96 MiB")
    with args.out.open("xb") as output:
        output.write(kit)
    print(f"Local kit assembled with {len(files)} files ({len(kit)} bytes). Keep it private.")


if __name__ == "__main__":
    main()
