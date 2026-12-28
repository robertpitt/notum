"""Exercise a real, two-way, offline project edit on two CLI installations.

Run send in a new folder on A, transfer its two packages to B, run answer
there and return only the resulting resolved.notum-project to A. Run check
on A with that file. Repeat in reverse. Never use untrusted projects.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from zipfile import ZipFile

from portable import ROOT, prepare

BASE = "base.notum-project"
INCOMING = "incoming.notum-project"
RESULT = "resolved.notum-project"


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def run(cli, *args, error=None):
    result = subprocess.run([cli, *args], capture_output=True, timeout=120)
    message = result.stderr.decode("utf-8", errors="replace")
    if error:
        require(result.returncode and error in message, f"Expected {error!r}, got {message!r}")
    else:
        require(not result.returncode, message)
    return result.stdout.decode("utf-8")


def revise(path, before, after):
    data = path.read_bytes()
    require(data.count(before) == 1, "fixture changed")
    path.write_bytes(data.replace(before, after))


def pack(cli, project, directory):
    run(cli, "pack", project / "main.notum", "--out", directory)
    return directory / "main.notum-project"


def send(cli, dest, work):
    folder = work / "author"
    prepare(folder)
    dest.mkdir(parents=True, exist_ok=False)
    (dest / BASE).write_bytes(pack(cli, folder, work / "original").read_bytes())
    revise(folder / "main.notum", b"Results }", b"New results }")
    revise(folder / "method.notum", b"Start a timer", b"Restart a timer")
    revise(folder / "observations.csv", b"1,60", b"1,47")
    revise(folder / "clock.svg", b"#eef5fa", b"#eefaff")
    (dest / INCOMING).write_bytes(pack(cli, folder, work / "changed").read_bytes())
    return {name: digest(dest / name) for name in [BASE, INCOMING]}


def answer(cli, dest, work, source):
    base, incoming = source / BASE, source / INCOMING
    before = (digest(base), digest(incoming))
    folder = work / "opened"
    run(cli, "unpack", base, "--out", folder)
    require(digest(pack(cli, folder, work / "roundtrip")) == before[0], "round trip changed")
    revise(folder / "method.notum", b"Start a timer", b"Set a timer")
    revise(folder / "observations.csv", b"1,60", b"1,59")
    revise(folder / "clock.svg", b"#eef5fa", b"#effaee")
    with (folder / "research.bib").open("ab") as f:
        f.write(b"\n")
    local = pack(cli, folder, work / "local")
    args = [cli, "reconcile", base, local, incoming, "--out", dest]
    run(*args, error="unresolved change")
    run(*args, "--local", "method.notum", error="unresolved change")
    run(*args, "--incoming", "research.bib", error="no conflict")
    run(*args, "--local", "method.notum", "--incoming", "method.notum", error="duplicate decision")
    require(not dest.exists(), "refused merge published files")
    run(*args, "--local", "method.notum", "--incoming", "observations.csv", "--incoming", "clock.svg")
    require(before == (digest(base), digest(incoming)), "changed an input")
    return dict(base=before[0], incoming=before[1], local=digest(local), result=digest(dest / RESULT))


def check(cli, source, work):
    package = source / RESULT
    folder = work / "received"
    run(cli, "unpack", package, "--out", folder)
    expected = work / "expected"
    prepare(expected)
    revise(expected / "main.notum", b"Results }", b"New results }")
    revise(expected / "method.notum", b"Start a timer", b"Set a timer")
    revise(expected / "observations.csv", b"1,60", b"1,47")
    revise(expected / "clock.svg", b"#eef5fa", b"#eefaff")
    with (expected / "research.bib").open("ab") as f:
        f.write(b"\n")
    require(digest(pack(cli, expected, work / "control")) == digest(package), "incorrect merge")
    outputs = []
    for project in [expected, folder]:
        out = work / (project.name + "-out")
        run(cli, "build", project / "main.notum", "--project-settings", "--bundle", "--out", out)
        bundle = out / "main.delivery.zip"
        with ZipFile(bundle) as archive:
            require(archive.testzip() is None, "bad archive member")
            html = archive.read("main.html")
            require(b"New results" in html and b"Set a timer" in html, "lost source edit")
        outputs.append(digest(bundle))
    require(outputs[0] == outputs[1], "delivery changed")
    return dict(result=digest(package), delivery=outputs[0])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["send", "answer", "check"])
    parser.add_argument("directory", type=Path, help="output for send or answer, input for check")
    parser.add_argument("--from", dest="source", type=Path, help="pair of sender packages for answer")
    parser.add_argument("--cli", type=Path, default=ROOT / "target/release/notum")
    args = parser.parse_args()
    if (args.action == "answer") != bool(args.source):
        parser.error("only answer requires --from")
    cli = args.cli.resolve(strict=True)
    (ROOT / "build").mkdir(exist_ok=True)
    with TemporaryDirectory(dir=ROOT / "build") as tmp:
        work = Path(tmp)
        if args.action == "send":
            report = send(cli, args.directory, work)
        elif args.action == "answer":
            report = answer(cli, args.directory, work, args.source)
        else:
            report = check(cli, args.directory, work)
    print(json.dumps(dict(step=args.action, cli=digest(cli), hashes=report), indent=2))


if __name__ == "__main__":
    main()
