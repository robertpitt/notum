"""End-to-end project checks driven through the browser editor's controls."""

from hashlib import sha256
import json
from pathlib import Path
from shutil import copytree
from tempfile import TemporaryDirectory
from zipfile import ZipFile


ROOT = Path(__file__).resolve().parents[3]
PAPER = ROOT / "apps/cli/tests/fixtures/roadmap/paper"


def read_package(data):
    size = int.from_bytes(data[:4], "little")
    directory = json.loads(data[4:4 + size])
    assert directory["version"] == 1 and directory["root"] == "main.notum"
    assert len(directory["fonts"]) == 64
    cursor = 4 + size
    files = {}
    for entry in directory["files"]:
        name = entry["path"]
        assert name not in files
        files[name] = data[cursor:cursor + entry["size"]]
        assert sha256(files[name]).hexdigest() == entry["sha256"]
        cursor += entry["size"]
    assert cursor == len(data)
    return files


def repack(original, files, **fields):
    # Valid hashes and lengths isolate dependency validation from byte corruption.
    entries = [{"path": name, "size": len(data), "sha256": sha256(data).hexdigest()}
               for name, data in sorted(files.items())]
    size = int.from_bytes(original[:4], "little")
    directory = json.loads(original[4:4 + size])
    directory.update(fields)
    directory["files"] = entries
    header = json.dumps(directory).encode()
    return len(header).to_bytes(4, "little") + header + b"".join(files[k] for k in sorted(files))


def import_package(page, data, stem="main"):
    with page.expect_file_chooser() as picker:
        command(page, "open project (.notum-project)")
    picker.value.set_files({"name": stem + ".notum-project", "mimeType": "application/octet-stream",
                            "buffer": data})


def command(page, query):
    modifier = "Meta" if page.evaluate("navigator.platform.startsWith('Mac')") else "Control"
    page.keyboard.press(modifier + "+k")
    page.wait_for_timeout(140)
    # The workspace may have a symbol selected after a dialog closes.
    page.keyboard.press(modifier + "+a")
    page.keyboard.insert_text(">" + query)
    page.keyboard.press("Enter")


def button(page, name):
    return page.get_by_role("button", name=name, exact=True)


def wait_paper(page, previous):
    page.wait_for_function("n => builds.length > n", arg=previous)
    assert page.evaluate("builds.at(-1).error ?? builds.at(-1).pages.length") == 3
    page.wait_for_timeout(200)


def download_project(page, stem="main"):
    command(page, "download project")
    with page.expect_download() as download:
        button(page, "Download").click()
    assert download.value.suggested_filename == stem + ".notum-project"
    return download.value.path()


def open_copy(page, index=0):
    previous = page.evaluate("builds.length")
    command(page, "open offline project")
    page.get_by_label("Offline project", exact=True).select_option(index=index)
    button(page, "Open").click()
    wait_paper(page, previous)


def edit_file(page, name, old, new):
    previous = page.evaluate("builds.length")
    command(page, "edit project file")
    page.get_by_label("Project file", exact=True).select_option(label=name)
    field = page.get_by_label("Project file contents")
    original = field.input_value()
    assert old in original
    field.fill(original.replace(old, new, 1))
    button(page, "Apply").click()
    wait_paper(page, previous)


def check_projects(page, url, observe):
    errors = []
    page.set_default_timeout(90000)
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.add_init_script(observe)
    page.goto(url)
    page.wait_for_function("builds.length && rasters.length")
    # Unreferenced files are local to the tab and excluded from the transfer.
    with TemporaryDirectory(dir=ROOT / "build") as tmp:
        folder = copytree(PAPER, Path(tmp) / "paper")
        (folder / "private.notum").write_text("This file stays local.")
        with page.expect_file_chooser() as picker:
            command(page, "open project folder")
        picker.value.set_files(folder)
        button(page, "Open").click()
        wait_paper(page, 1)

    transfer = download_project(page).read_bytes()
    files = read_package(transfer)
    expected = ["main.notum", "method.notum", "observations.csv", "research.bib", "clock.svg"]
    assert files == {name: (PAPER / name).read_bytes() for name in expected}
    missing = {k: v for k, v in files.items() if k != "method.notum"}
    for invalid, name in [
        (repack(transfer, files | {"private.notum": b"Private"}), "unexpected"),
        (repack(transfer, missing), "method.notum"),
        (repack(transfer, files, fonts="0" * 64), "font set"),
    ]:
        import_package(page, invalid)
        dialog = page.get_by_role("dialog", name="Unable to open project")
        assert name in dialog.inner_text()
        button(page, "OK").click()
        assert page.evaluate("builds.length") == 2
    import_package(page, transfer)
    wait_paper(page, 2)
    assert page.evaluate("JSON.stringify(builds[1].pages) === JSON.stringify(builds[2].pages)")
    # Simply opening or downloading a project must not opt it into offline storage.
    assert page.evaluate("""async () => !navigator.serviceWorker.controller &&
        !(await indexedDB.databases()).some(db => db.name.startsWith("notum:")) &&
        !(await caches.keys()).some(name => name.startsWith("notum-shell:"))""")
    page.evaluate("""async () => {
        await caches.open("notum-shell:" + location.href + "sibling/:other");
        await caches.open("notum-shell:" + location.href + ":old");
    }""")
    command(page, "save project offline")
    page.wait_for_function("navigator.serviceWorker.controller && document.querySelector('#storage').textContent")
    assert page.evaluate(r"""async () => {
        const prefix = "notum-shell:" + location.href;
        const names = await caches.keys();
        const shell = names.filter(name => name.startsWith(prefix + ":"));
        if (!names.includes(prefix + "sibling/:other") || shell.length !== 1 ||
            shell[0] === prefix + ":old") return false;
        const requests = await (await caches.open(shell[0])).keys();
        return requests.some(r => r.url.endsWith(".wasm")) && requests.every(r =>
            r.url.startsWith(location.href) &&
            /([.](html|js|wasm)|\/manifest\.webmanifest|\/notum-(192|512)\.png)$/.test(r.url));
    }""")
    page.context.set_offline(True)
    try:
        response = page.reload()
        assert response.from_service_worker and not page.evaluate("navigator.onLine")
        page.wait_for_function("builds.length && rasters.length")
        open_copy(page)
        # A second tab takes the same initial version before either edits.
        open_copy(page)
        edit_file(page, "method.notum", "We follow", "See [@Diaz]. We follow")
        page.wait_for_function("document.querySelector('#storage').textContent")
        assert page.evaluate("JSON.stringify(builds.at(-1).pages) !== JSON.stringify(builds[1].pages)")
        command(page, "previous tab")
        edit_file(page, "observations.csv", "10,6", "10,7")
        page.get_by_role("dialog", name="Both copies preserved").wait_for()
        button(page, "OK").click()
        response = page.reload()
        assert response.from_service_worker and not page.evaluate("navigator.onLine")
        page.wait_for_function("builds.length && rasters.length")
        open_copy(page, 0)
        fork = read_package(download_project(page).read_bytes())
        open_copy(page, 1)
        original = read_package(download_project(page).read_bytes())
        assert fork["observations.csv"] == files["observations.csv"].replace(b"10,6", b"10,7")
        assert fork["method.notum"] == files["method.notum"]
        assert original["method.notum"] == files["method.notum"].replace(b"We follow", b"See [@Diaz]. We follow")
        assert original["observations.csv"] == files["observations.csv"]
        # Cancelling a render must discard its archive and release the next job.
        command(page, "export all png pages")
        button(page, "Cancel").click()
        command(page, "export all svg pages")
        with page.expect_download() as images:
            button(page, "Download ZIP").click()
        with ZipFile(images.value.path()) as archive:
            expected = page.evaluate("builds.at(-1).pages")
            assert archive.namelist() == [f"page-{i + 1}.svg" for i in range(len(expected))]
            assert [archive.read(name).decode() for name in archive.namelist()] == expected
        with page.expect_download() as latex:
            command(page, "export latex project")
        with ZipFile(latex.value.path()) as archive:
            assert archive.testzip() is None
            assert b"Diaz" in archive.read("main.tex")
        command(page, "export pdf profile")
        page.get_by_label("Document title").fill("A & B <proof>")
        with page.expect_download() as proof:
            button(page, "Download").click()
        data = proof.value.path().read_bytes()
        assert b"pdfuaid:part" in data and b"A &amp; B &lt;proof&gt;" in data
    finally:
        page.context.set_offline(False)
    assert not errors, errors
    print("Project folder, transfer, offline reopening, conflicting edits, LaTeX and PDF/UA-1 candidate passed.")
