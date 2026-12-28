"""Private mobile XeTeX qualification. Only the approved worker JS is bundled."""
import argparse
import base64
import json
import re
import sys
import tempfile
from zipfile import ZipFile
from pathlib import Path
import plistlib
import shutil
import time

ROOT = Path(__file__).resolve().parents[3]
IOS = ROOT / "apps/ios"
BUNDLE = "dev.notum.localproof"


def build_ios(run, work):
    app = work / "LocalProof.app"
    app.mkdir()
    sdk = run("xcrun", "--sdk", "iphonesimulator", "--show-sdk-path")
    run("xcrun", "--sdk", "iphonesimulator", "swiftc", "-target", "arm64-apple-ios17.0-simulator",
        "-sdk", sdk, IOS / "Notum/OfflineTeX.swift", IOS / "tools/TeXProof.swift", "-o", app / "LocalProof")
    (app / "Info.plist").write_bytes(plistlib.dumps({
        "CFBundleName": "LocalProof", "CFBundleIdentifier": BUNDLE,
        "CFBundleExecutable": "LocalProof", "CFBundlePackageType": "APPL",
        "CFBundleVersion": "1", "CFBundleShortVersionString": "1.0",
        "LSRequiresIPhoneOS": True, "MinimumOSVersion": "17.0", "UIDeviceFamily": [1, 2],
        "UILaunchScreen": {},
    }))
    for script in (IOS / "Notum/TeXBridge.js", ROOT / "apps/editor/web/tex-worker.js"):
        shutil.copyfile(script, app / script.name)
    run("codesign", "--sign", "-", app)
    return app


def ios(run, uid, app, kit, papers, out):
    def sim(command, *args):
        return run("xcrun", "simctl", command, uid, *args)

    sim("install", app)
    try:
        folder = Path(sim("get_app_container", BUNDLE, "data")) / "Documents"
        incoming = folder / "input"
        incoming.mkdir()
        shutil.copyfile(kit, incoming / "test.notum-tex")
        for paper in papers:
            shutil.copyfile(paper, incoming / paper.name)
        sim("launch", BUNDLE)
        progress = {}
        for _ in range(90 * len(papers)):
            if (folder / "progress.json").is_file():
                updated = json.loads((folder / "progress.json").read_bytes())
                if progress != updated:
                    print(f"iOS {len(updated)}/{len(papers)}", updated, flush=True)
                    progress = updated
            if (folder / "results.json").is_file():
                break
            time.sleep(1)
        else:
            raise TimeoutError("iOS TeX proof did not finish")
        out.mkdir()
        for paper in papers:
            for ext in (".pdf", ".json"):
                member = folder / (paper.stem + ext)
                if member.is_file():
                    shutil.copyfile(member, out / member.name)
        result = json.loads((folder / "results.json").read_bytes())
        if result != {paper.stem: "OK" for paper in papers}:
            raise RuntimeError(f"iOS TeX proof failed: {result!r}")
        return result
    finally:
        sim("uninstall", BUNDLE)


def android(adb, kit, papers, out):
    # Use an app-private cache on the disposable emulator. Nothing is copied
    # into shared storage or passed to another application.
    cache = "cache/private-tex"
    package = "dev.notum.android"

    def private(*args, **options):
        return adb("shell", "-T", "run-as", package, *args, **options)

    private("mkdir", cache)
    try:
        for path, name in [(kit, "test.notum-tex"), *((paper, paper.name) for paper in papers)]:
            private("sh", "-c", f"'cat > {cache}/{name}'", data=path.read_bytes())
        result = adb("shell", "am", "instrument", "-w", "-e", "localTex", "yes",
                     "-e", "class", f"{package}.TeXProofTest",
                     f"{package}.test/androidx.test.runner.AndroidJUnitRunner",
                     timeout=140 * len(papers))
        if "OK (1 test)" not in result:
            raise RuntimeError(result[-2500:])
        out.mkdir()
        for paper in papers:
            for ext in (".pdf", ".json"):
                file = paper.stem + ext
                contents = private("base64", f"{cache}/{file}")
                (out / file).write_bytes(base64.b64decode(contents))
        return {paper.stem: "OK" for paper in papers}
    finally:
        private("rm", "-r", cache)


def edited_copy(source, folder, edits):
    destination = folder / (source.stem + "-edited.zip")
    with ZipFile(source) as current, ZipFile(destination, "x") as changed:
        for entry in current.infolist():
            data = current.read(entry)
            if entry.filename == "main.tex":
                text = data.decode()
                for before, after in edits:
                    if text.count(before) != 1:
                        raise ValueError(f"Changed TeX edit anchor {before!r}")
                    text = text.replace(before, after)
                data = text.encode()
            changed.writestr(entry, data)
    return destination


def verify_proof(folder, paper, cli):
    edited = paper.stem.endswith("-edited")
    pdf = folder / (paper.stem + ".pdf")
    details = json.loads((folder / (paper.stem + ".json")).read_bytes())
    cli.require(not details["issues"], str(details["issues"][:3]))
    cli.verify_fraction(pdf, "7" if edited else "1")
    text = " ".join(cli.run("pdftotext", "-layout", pdf, "-").split())
    prose = " ".join(cli.run("pdftotext", pdf, "-").split())
    phrase, value = ("Restart the timer", "47") if edited else ("Start a timer", "60")
    cli.require(phrase in prose and re.search(r"\b1 " + value + r" 30 20 15\b", text),
                f"Prose or table did not survive in {paper.name}")
    cli.require({"rate", "log", "timeline", "trend"} <= set(details["labels"]), "Missing labels")
    order = "Jones,Smith_2020" if edited else "Smith_2020,Jones"
    cli.require(order in ",".join(details["citations"]), f"Incorrect citation order in {paper.name}")
    cli.require(all(key in details["bibliography"] for key in ("Smith_2020", "Jones")), "Missing bibliography")
    return {"pdf": cli.digest(pdf), "zip": cli.digest(paper), "warnings": sorted(details["warnings"])}


def compare_browser(results, browser, kit):
    """Compare proof bytes even when the edited ZIP was repacked by Python."""
    if browser["kit"] != kit:
        raise ValueError("The Chromium and mobile TeX kits differ.")
    for name, result in results.items():
        edited = name.endswith("-edited")
        template = name.removesuffix("-edited")
        proof = browser["templates"][template]["edited" if edited else "original"]
        if not edited and proof["project"] != result["zip"]:
            raise ValueError(f"Different source ZIP for {template}")
        if proof["pdf"] != result["pdf"]:
            raise ValueError(f"Different proof PDF for {name}")


def main():
    import qualify_mobile as mobile

    sys.path.insert(0, str(ROOT / "apps/cli/tools"))
    import qualify_publications as cli

    parser = argparse.ArgumentParser(description=__doc__)
    for flag in ("kit", "out"):
        parser.add_argument("--" + flag, required=True, type=lambda p: Path(p).resolve())
    inputs = parser.add_mutually_exclusive_group(required=True)
    inputs.add_argument("--verified", type=Path, help="Verified mobile project report directory")
    inputs.add_argument("--archives", type=Path, help="Browser ZIP directory from qualify_projects.py --zips")
    parser.add_argument("--browser-report", type=Path, help="Matching qualify_projects.py JSON")
    parser.add_argument("--browser-proofs", type=Path, help="Compare PDFs against check_tex.py JSON")
    parser.add_argument("--ios-runtime", default="com.apple.CoreSimulator.SimRuntime.iOS-18-6")
    parser.add_argument("--emulator", type=Path)
    parser.add_argument("--device", action="append", choices=("android", *mobile.SIMULATORS))
    parser.add_argument("--template", action="append", choices=mobile.TEMPLATES)
    args = parser.parse_args()
    mobile.verify(args.kit.is_file() and args.kit.stat().st_size <= 96 << 20, "Expected a private .notum-tex kit")
    devices = args.device or ["android", *mobile.SIMULATORS]
    if bool(args.archives) != bool(args.browser_report):
        parser.error("Use --archives and --browser-report together.")
    if args.browser_proofs and not args.archives:
        parser.error("--browser-proofs requires --archives.")
    if "android" in devices and not args.emulator:
        parser.error("Specify --emulator for Android.")
    baseline = json.loads(((args.verified / "report.json") if args.verified else args.browser_report).read_bytes())
    browser = json.loads(args.browser_proofs.read_bytes()) if args.browser_proofs else None
    args.out.mkdir(parents=True, exist_ok=False)
    run = mobile.run
    report = {"kit": cli.digest(args.kit), "worker": cli.digest(ROOT / "apps/editor/web/tex-worker.js"),
              "bridge": cli.digest(IOS / "Notum/TeXBridge.js"), "targets": {}}
    with tempfile.TemporaryDirectory(prefix="tex-", dir=args.out) as tmp:
        work = Path(tmp)
        app = None
        for device in devices:
            print(f"Checking {device}", flush=True)
            if args.archives:
                source = args.archives
                mobile.verify(mobile.checksums(source) == {k + ".zip": v for k, v in baseline["templates"].items()},
                              "Browser exports changed")
            else:
                source = args.verified / device / "paper"
                digests = json.dumps(mobile.checksums(source), sort_keys=True).encode()
                mobile.verify(mobile.sha(digests) == baseline[device]["paper"]["sha256"], "Paper artifacts changed")
            edited = work / device
            edited.mkdir()
            papers = []
            for name in args.template or mobile.TEMPLATES:
                archive = source / (name + ".zip")
                papers.extend([archive, edited_copy(archive, edited, cli.EDITS)])
            out = args.out / device
            if device == "android":
                run("./gradlew", "--offline", ":app:assembleDebug", ":app:assembleDebugAndroidTest",
                    cwd=mobile.GRADLE, timeout=1200)
                with mobile.emulator(args, work) as adb:
                    mobile.install(adb)
                    print("Android ready", flush=True)
                    android(adb, args.kit, papers, out)
            else:
                app = app or build_ios(run, work)
                runtime = args.ios_runtime if args.archives else baseline["ios_runtime"]
                with mobile.simulator(mobile.SIMULATORS[device], runtime) as uid:
                    print("iOS ready", flush=True)
                    ios(run, uid, app, args.kit, papers, out)
            results = {paper.stem: verify_proof(out, paper, cli) for paper in papers}
            if browser is not None:
                compare_browser(results, browser, report["kit"])
            report["targets"][device] = results
            (args.out / "report.json").write_text(json.dumps(report, sort_keys=True, indent=2) + "\n")
            print(device, "all proof checks passed", flush=True)


if __name__ == "__main__":
    main()
