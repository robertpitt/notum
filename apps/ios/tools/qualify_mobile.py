#!/usr/bin/env python3
"""Compare fresh mobile publications and an edited offline handoff with the CLI.

Creates and disposes of its own ARM64 AVD and two iOS simulators. Never selects
an existing device. Inputs and outputs remain local. See apps/ios/README.md.
"""
import argparse
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import socket
import struct
import subprocess
import tempfile
import sys
import time
import uuid

ROOT = Path(__file__).resolve().parents[3]
ANDROID = ROOT / "apps/android"
GRADLE = ANDROID / "platform/android"
FIXTURES = ROOT / "apps/cli/tests/fixtures/roadmap"
SCRATCH = ROOT / "build/m4-mobile"
CASES = {"paper": "paper/main", "book": "book/main", "design": "design/main",
         "teaching": "teaching/handout", "notes": "teaching/notes",
         "exercises": "teaching/exercises", "answers": "teaching/answers",
         "slides": "teaching/slides", "portable": "portable/main"}
TEMPLATES = "article report book thesis ieee acm springer elsevier lncs revtex".split()
SIMULATORS = {"iphone": "iPhone-16", "ipad": "iPad-Pro-11-inch-M4-8GB"}
RUNNER = "dev.notum.android.test/androidx.test.runner.AndroidJUnitRunner"


def run(*command, cwd=ROOT, timeout=240, data=None, check=True):
    result = subprocess.run(command, cwd=cwd, timeout=timeout, capture_output=True, input=data)
    output = result.stdout.decode(errors="replace")
    if check and result.returncode:
        why = output + result.stderr.decode(errors="replace")
        raise RuntimeError(f"{command[0]} exited {result.returncode}\n{why[-2500:]}")
    return output.strip()


def verify(ok, reason):
    if not ok:
        raise RuntimeError(reason)


def sha(blob):
    return hashlib.sha256(blob).hexdigest()


def checksums(folder):
    return {p.name: sha(p.read_bytes()) for p in sorted(folder.iterdir())
            if p.is_file() and not p.name.startswith(".")}


def references(args, work):
    reference = args.out / "reference"
    reference.mkdir()
    for group, relative in CASES.items():
        source = (FIXTURES / relative).with_suffix(".notum")
        title = f"Study & test <2026> / {group}"
        if group == "portable":
            source = work / "font-project/main.notum"
            run(sys.executable, "-B", ROOT / "apps/cli/tools/portable.py", source.parent)
            request = source.with_suffix(".notum.settings.json")
            settings = json.loads(request.read_text(encoding="utf8"))
            settings.update(rgb_sha256=sha(args.rgb_icc.read_bytes()), printer_sha256=sha(args.printer_icc.read_bytes()),
                            condition="Generic CMYK test", bleed_mm=3)
            settings["formats"].extend(["pdf-a2u", "press-proof"])
            request.write_text(json.dumps(settings, sort_keys=True), encoding="utf8")
            title = "A clock for the sampling bench"
        folder = reference / group
        pack = work / f"package-{group}"
        run(args.cli, "pack", source, "--out", pack)
        run(args.cli, "build", source, "--out", folder, "--format",
            "pdf,html,svg,png,pdf-a2u,pdf-ua1,press-proof",
            "--pdf-title", title, "--rgb-icc", args.rgb_icc,
            "--printer-icc", args.printer_icc, "--print-condition", "Generic CMYK test",
            "--bleed-mm", "3")
        archive = pack / f"{source.stem}.notum-project"
        shutil.copyfile(archive, folder / archive.name)
        if group == "portable":
            run(args.cli, "build", source, "--project-settings", "--bundle", "--out", work / "portable-bundle",
                "--rgb-icc", args.rgb_icc, "--printer-icc", args.printer_icc)
            shutil.copyfile(work / "portable-bundle/main.delivery.zip", folder / "requested.zip")
            run(args.cli, "latex", source, "--template", "article", "--zip", "--out", work / "portable-zip")
            shutil.copyfile(work / "portable-zip/main.zip", folder / "article.zip")
        if group != "paper":
            continue
        for template in TEMPLATES:
            destination = work / template
            run(args.cli, "latex", source, "--template", template, "--zip", "--out", destination)
            shutil.copyfile(destination / "main.zip", folder / f"{template}.zip")

        project = work / "edited"
        run(args.cli, "unpack", archive, "--out", project)
        for name, old, new in [
            ("main.notum", "Compare the columns", "Mobile citation [@Jones]. Compare the columns"),
            ("method.notum", "[@Smith_2020, p. 3]", "[@Jones]"),
        ]:
            file = project / name
            text = file.read_text(encoding="utf8")
            verify(text.count(old) == 1, f"Update the edit anchor in {name}")
            file.write_text(text.replace(old, new), encoding="utf8")
        run(args.cli, "pack", project / source.name, "--out", work / "edited-pack")
        run(args.cli, "build", project / source.name, "--format", "pdf,html",
            "--out", reference / "exchange")
        shutil.copyfile(work / "edited-pack/main.notum-project", reference / "exchange/main.notum-project")
        for suffix in ("pdf", "notum-project"):
            shutil.copyfile(reference / f"exchange/main.{suffix}", folder / f"edited.{suffix}")
    return reference


def compare(expected, folder):
    wanted, actual = checksums(expected), checksums(folder)
    differences = [k for k in wanted.keys() | actual.keys() if wanted.get(k) != actual.get(k)]
    verify(not differences, f"{folder} differs from CLI in {sorted(differences)[:8]}")
    print(f"{folder.parent.name} {folder.name} matched all {len(actual)} files", flush=True)
    return {"files": len(actual), "sha256": sha(json.dumps(actual, sort_keys=True).encode())}


def build_android(args):
    run("cargo", "ndk", "-t", "arm64-v8a", "-P", "26", "test", "--locked", "--offline",
        "--lib", "--no-run", cwd=ANDROID, timeout=1200)
    if args.android_test:
        executable = args.android_test
    else:
        target = Path(os.environ.get("CARGO_TARGET_DIR", ANDROID / "target"))
        matches = [p for p in (target / "aarch64-linux-android/debug").rglob("notum_android-*")
                   if p.is_file() and not p.suffix and os.access(p, os.X_OK)]
        # cargo-ndk consumes Cargo's JSON messages. A changed dependency
        # graph may leave older test executables in the same target tree.
        verify(matches, "Specify the newly built executable with --android-test")
        executable = max(matches, key=lambda p: p.stat().st_mtime_ns)
        verify(executable.stat().st_mtime_ns >= (ANDROID / "src/document/qualification.rs").stat().st_mtime_ns,
               "Stale Android test binary. Check CARGO_TARGET_DIR or set --android-test.")
    run("./gradlew", "--offline", ":app:assembleDebug", ":app:assembleDebugAndroidTest",
        cwd=GRADLE, timeout=1200)
    return executable


def free_port_pair():
    for port in range(5584, 5682, 2):
        with socket.socket() as a, socket.socket() as b:
            try:
                a.bind(("127.0.0.1", port))
                b.bind(("127.0.0.1", port + 1))
                return port
            except OSError:
                pass
    raise RuntimeError("No free emulator ports")


@contextmanager
def emulator(args, work):
    avds = work / "avds"
    name = "NotumTest_" + uuid.uuid4().hex[:12]
    model = avds / f"{name}.avd"
    model.mkdir(parents=True)
    (avds / f"{name}.ini").write_text(f"avd.ini.encoding=UTF-8\npath={model}\ntarget=android-33\n")
    (model / "config.ini").write_text(f"""AvdId={name}
avd.ini.displayname={name}
avd.ini.encoding=UTF-8
abi.type=arm64
hw.cpu.arch=arm64
hw.cpu.ncore=4
hw.device.name=pixel_4
hw.gpu.enabled=yes
hw.gpu.mode=host
hw.keyboard=yes
hw.lcd.density=440
hw.lcd.height=2280
hw.lcd.width=1080
hw.ramSize=3072
hw.sdCard=no
hw.camera.back=none
hw.camera.front=none
hw.audioInput=no
image.sysdir.1=system-images/android-33/google_apis/arm64-v8a
tag.id=google_apis
disk.dataPartition.size=6442450944
""")
    port = free_port_pair()
    adb_bin = Path(os.environ["ANDROID_HOME"]) / "platform-tools/adb"

    def adb(*commands, **options):
        return run(adb_bin, "-s", f"emulator-{port}", *commands, **options)

    run(adb_bin, "start-server")
    process = subprocess.Popen(
        [args.emulator, "-avd", name, "-port", str(port), "-no-snapshot", "-no-window",
         "-no-audio", "-gpu", "host", "-feature", "Vulkan", "-no-boot-anim"],
        env=dict(os.environ, ANDROID_AVD_HOME=str(avds)),
        stdout=subprocess.DEVNULL, stderr=subprocess.STDOUT)
    try:
        for _ in range(150):
            verify(process.poll() is None, "Emulator exited during startup")
            if adb("shell", "getprop", "sys.boot_completed", check=False) == "1":
                break
            time.sleep(1)
        else:
            raise TimeoutError("Disposable emulator did not start")
        verify(adb("emu", "avd", "name").splitlines()[0] == name, "Unexpected Android target")
        adb("shell", "svc", "wifi", "disable")
        adb("shell", "svc", "data", "disable")
        yield adb
    finally:
        if process.poll() is None:
            if name in adb("emu", "avd", "name", check=False).splitlines():
                adb("emu", "kill", check=False)
            try:
                process.wait(timeout=30)
            except subprocess.TimeoutExpired:
                process.terminate()
                process.wait(timeout=30)


def install(adb):
    apks = GRADLE / "app/build/outputs/apk"
    for path in ["debug/app-debug.apk", "androidTest/debug/app-debug-androidTest.apk"]:
        verify("Success" in adb("install", apks / path), "Test APK installation failed")


def instrumentation(adb):
    install(adb)
    results = {}
    for trial, phase in [("DocumentIntegrationTest", ""), ("EditorTest#editSaveAndReopen", ""),
                         ("SessionTest#processRecovery", "write"), ("SessionTest#processRecovery", "read"),
                         ("ProjectTransferTest", ""), ("EditorTest#exportAllPages", "")]:
        flags = ["-e", "phase", phase] if phase else []
        raw = adb("shell", "am", "instrument", "-w", *flags,
                  "-e", "class", f"dev.notum.android.{trial}", RUNNER)
        passed = re.search(r"OK \((\d+) tests?\)", raw)
        verify(passed, raw[-1500:])
        results[trial + ("-" + phase if phase else "")] = int(passed.group(1))
        if phase == "write":
            adb("shell", "am", "force-stop", "dev.notum.android")
    return results


def stream_profiles(args):
    frames = []
    for path in (args.rgb_icc, args.printer_icc):
        verify(132 <= path.stat().st_size <= 16 << 20, "Unexpected ICC size")
        data = path.read_bytes()
        frames.append(struct.pack("<I", len(data)) + data)
    return b"".join(frames)


def android_publish(adb, group, archive, folder, profiles):
    # Commands contain only fixed test names. The two local ICC inputs are
    # streamed as bytes, never installed or written as standalone profiles.
    base = "/data/local/tmp"
    adb("push", archive, base + "/incoming.notum-project")
    output = base + "/" + folder.name
    raw = adb("shell", "-T", f"NOTUM_ANDROID_WORKFLOW={group}",
              f"NOTUM_ANDROID_PAPER={base}/incoming.notum-project", f"NOTUM_ANDROID_OUTPUT={output}",
              "NOTUM_ANDROID_STREAM_ICC=1", base + "/mobile-test", "transfer_paper_for_review",
              "--ignored", "--nocapture", data=profiles)
    verify("1 passed" in raw, raw[-1000:])
    adb("pull", output, folder)


@contextmanager
def simulator(model, runtime):
    uid = run("xcrun", "simctl", "create", "NotumTest-" + uuid.uuid4().hex[:10],
              f"com.apple.CoreSimulator.SimDeviceType.{model}", runtime)
    verify(str(uuid.UUID(uid)).lower() == uid.lower(), "No new simulator")
    try:
        run("xcrun", "simctl", "bootstatus", uid, "-b")
        yield uid
    finally:
        run("xcrun", "simctl", "shutdown", uid, check=False)
        run("xcrun", "simctl", "delete", uid)


def ios_publish(args, uid, binary, group, archive, folder):
    run("xcrun", "simctl", "spawn", uid, binary, ROOT, "--qualify", group, archive, folder,
        args.rgb_icc, args.printer_icc, timeout=360)


def qualify(args, work):
    report = {"ios_runtime": args.ios_runtime, "android_api": 33,
              "emulator": run(args.emulator, "-version").splitlines()[0],
              "rust": run("rustc", "--version"), "swift": run("xcrun", "swiftc", "--version").splitlines()[0],
              "cli_sha256": sha(args.cli.read_bytes())}
    print("Preparing reference builds", flush=True)
    reference = references(args, work)
    print("Building Android", flush=True)
    android_bin = build_android(args)
    ios_bin = args.ios_test
    if ios_bin:
        verify(ios_bin.stat().st_mtime_ns >= (ROOT / "apps/ios/Qualification.swift").stat().st_mtime_ns,
               "Stale simulator test binary")
    else:
        print("Building iOS", flush=True)
        ios_bin = work / "ios-test"
        run(ROOT / "apps/ios/smoke.sh", "--build-simulator", ios_bin, timeout=1200)
    profiles = stream_profiles(args)
    android = args.out / "android"
    android.mkdir()
    print("Starting disposable emulator", flush=True)
    with emulator(args, work) as adb:
        print("Exercising Android app integration", flush=True)
        report["instrumentation"] = instrumentation(adb)
        adb("push", android_bin, "/data/local/tmp/mobile-test")
        adb("shell", "chmod", "700", "/data/local/tmp/mobile-test")
        report["android"] = {}
        for group, relative in CASES.items():
            name = Path(relative).name + ".notum-project"
            android_publish(adb, group, reference / group / name, android / group, profiles)
            report["android"][group] = compare(reference / group, android / group)

        for device, model in SIMULATORS.items():
            ios = args.out / device
            ios.mkdir()
            report[device] = {}
            with simulator(model, args.ios_runtime) as uid:
                smoke = run("xcrun", "simctl", "spawn", uid, ios_bin, ROOT)
                verify("UIDocument creation" in smoke, smoke[-1000:])
                for group, relative in CASES.items():
                    name = Path(relative).name + ".notum-project"
                    ios_publish(args, uid, ios_bin, group, android / group / name, ios / group)
                    if group == "paper":
                        # A distinct process must find the previous process's checkpoint.
                        ios_publish(args, uid, ios_bin, "recover", android / group / name, ios / group)
                    report[device][group] = compare(reference / group, ios / group)
                ios_publish(args, uid, ios_bin, "exchange",
                            android / "paper/edited.notum-project", ios / "exchange")
                report[device]["from_android"] = compare(reference / "exchange", ios / "exchange")
            returned = android / f"from_{device}"
            android_publish(adb, "exchange", ios / "paper/edited.notum-project", returned, None)
            report["android"][returned.name] = compare(reference / "exchange", returned)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for flag in ["cli", "emulator", "rgb-icc", "printer-icc", "out"]:
        parser.add_argument("--" + flag, required=True, type=lambda p: Path(p).resolve())
    parser.add_argument("--android-test", type=lambda p: Path(p).resolve())
    parser.add_argument("--ios-test", type=lambda p: Path(p).resolve(),
                        help="Reuse the matching smoke.sh --build-simulator executable")
    parser.add_argument("--ios-runtime", default="com.apple.CoreSimulator.SimRuntime.iOS-18-6")
    args = parser.parse_args()
    os.environ.setdefault("CARGO_BUILD_JOBS", "3")
    SCRATCH.mkdir(parents=True, exist_ok=True)
    args.out.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(prefix="devices-", dir=SCRATCH) as directory:
        report = qualify(args, Path(directory))
    (args.out / "report.json").write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
    print("Mobile comparison passed", args.out / "report.json")


if __name__ == "__main__":
    main()
