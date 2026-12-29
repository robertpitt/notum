"""Emit a self-contained service worker for one complete editor build."""
from base64 import b64encode
import hashlib
import json
from pathlib import Path
import re
import shutil
import sys


def install_assets(site: Path, assets: Path):
    # Pages puts runtime assets under a revision directory. Keep the app's
    # launch URL, identity and file associations at the stable site root.
    root = "../" * len(assets.relative_to(site).parts) or "./"
    source = Path(__file__).parent
    manifest = json.loads((source / "manifest.webmanifest").read_text())
    manifest["scope"] = manifest["start_url"] = root
    for handler in manifest["file_handlers"]:
        handler["action"] = root
    destination = assets / "manifest.webmanifest"
    destination.write_text(json.dumps(manifest, indent=2) + "\n")
    yield destination
    for icon in manifest["icons"]:
        yield shutil.copyfile(source.parent / "packaging/icons" / icon["src"], assets / icon["src"])


def generate(site: Path, assets: Path):
    # wasm-bindgen hashes the snippet directory. Ignore previous builds left
    # alongside the current one and cache only the modules the glue imports.
    glue = assets / "notum-editor.js"
    snippets = re.findall(r"""from ['"](\./snippets/[^'"]+\.js)['"]""", glue.read_text())
    if not snippets:
        raise ValueError("no browser bindings in the editor")
    paths = [site / "index.html", *install_assets(site, assets), glue, assets / "notum-editor_bg.wasm",
             assets / "compiler.js", assets / "raster.js", assets / "tex-worker.js", *(assets / name for name in snippets)]
    version = hashlib.sha256()
    urls = {}
    for path in paths:
        name = path.relative_to(site).as_posix()
        digest = hashlib.sha256(path.read_bytes()).digest()
        urls[name] = "sha256-" + b64encode(digest).decode("ascii")
        version.update(name.encode())
        version.update(digest)
    worker = Path(__file__).with_name("offline.js").read_text()
    version.update(worker.encode())
    (site / "offline.js").write_text(
        f"const BUILD = '{version.hexdigest()}';\n"
        f"const ASSETS = {json.dumps(urls)};\n" + worker
    )


if __name__ == "__main__":
    generate(Path(sys.argv[1]), Path(sys.argv[2]))
