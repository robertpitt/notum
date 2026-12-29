"""Exercise app launches and drag/drop against the real browser editor."""

from urllib.parse import urljoin

from check_projects import button, command


def check_pwa(page, url, observe):
    errors = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.add_init_script(observe)
    # Chromium delivers files through launchQueue even if the OS opens the
    # app before Wasm starts. Substitute just the OS delivery mechanism.
    page.add_init_script("""
        window.fileHandle = async (name, contents) => {
            const root = await navigator.storage.getDirectory();
            const handle = await root.getFileHandle(name, {create: true});
            const writer = await handle.createWritable();
            await writer.write(contents);
            await writer.close();
            return handle;
        };
        const first = fileHandle("first.notum", "Cold launch.");
        Object.defineProperty(window, "launchQueue", {value: {
            async setConsumer(consumer) {
                window.launch = consumer;
                consumer({files: [await first]});
            }
        }});
        window.drop = (name, content) => {
            const dataTransfer = new DataTransfer();
            dataTransfer.items.add(new File([content], name));
            const target = document.querySelector("canvas");
            return ["dragover", "drop"].every(type => !target.dispatchEvent(
                new DragEvent(type, {dataTransfer, bubbles: true, cancelable: true})));
        };
    """)
    page.goto(url)
    page.wait_for_function("document.title === 'first.notum' && builds.some(b => b.pages?.length === 1)")
    manifest_url = page.locator('link[rel="manifest"]').evaluate("link => link.href")
    manifest = page.request.get(manifest_url).json()
    assert manifest["display"] == "standalone"
    assert manifest["launch_handler"]["client_mode"] == "focus-existing"
    for field in ["start_url", "scope"]:
        assert urljoin(manifest_url, manifest[field]) == url
    handler, = manifest["file_handlers"]
    assert urljoin(manifest_url, handler["action"]) == url
    assert handler["accept"] == {"text/x-notum": [".notum"]}
    assert {i["sizes"] for i in manifest["icons"]} == {"192x192", "512x512"}
    for icon in manifest["icons"]:
        data = page.request.get(urljoin(manifest_url, icon["src"])).body()
        assert data[:8] == b"\x89PNG\r\n\x1a\n"
        assert "x".join(str(int.from_bytes(data[n:n+4], "big")) for n in [16, 20]) == icon["sizes"]

    # Installing the shell must not save a document. Verify that a reload
    # can deliver a fresh OS file entirely through the cached application.
    page.evaluate("dispatchEvent(new Event('appinstalled'))")
    page.wait_for_function("navigator.serviceWorker.controller")
    assert page.evaluate("""async () => !(await indexedDB.databases()).some(db =>
        db.name.startsWith("notum:"))""")
    page.context.set_offline(True)
    try:
        assert page.reload().from_service_worker
        page.wait_for_function("document.title === 'first.notum' && rasters.length > 0")
        assert page.evaluate("""async () => {
            const manifest = document.querySelector('link[rel=manifest]').href;
            const icons = (await (await fetch(manifest)).json()).icons;
            for (const {src} of icons) if (!(await fetch(new URL(src, manifest))).ok) return false;
            return true;
        }""")
        # Dirty tabs must survive a second OS launch and an ordinary drop.
        command(page, "write")
        page.wait_for_timeout(200)
        modifier = "Meta" if page.evaluate("navigator.platform.startsWith('Mac')") else "Control"
        page.keyboard.press(modifier + "+a")
        page.keyboard.insert_text("Unsaved proof.")
        dirty = "!window.dispatchEvent(new Event('beforeunload', {cancelable:true}))"
        page.wait_for_function(dirty)
        page.evaluate("async () => launch({files: [await fileHandle('second.notum', 'Second.')]})")
        page.wait_for_function("document.title === 'second.notum'")
        assert page.evaluate(dirty)
        assert page.evaluate("drop('third.notum', 'Third.')")
        page.wait_for_function("document.title === 'third.notum'")
        assert page.evaluate(dirty)
        command(page, "read")
        page.wait_for_timeout(200)
        for data, message in [
            ("drop('bad.txt', 'text')", ".notum"),
            ("drop('bad.notum', new Uint8Array([255]))", "UTF-8"),
            ("drop('large.notum', new Uint8Array(16 * 1024 * 1024 + 1))", "16 MiB"),
        ]:
            assert page.evaluate(data)
            assert message in page.get_by_role("dialog", name="Unable to open project").inner_text()
            button(page, "OK").click()
            assert page.title() == "third.notum"
        for title in ["second.notum", "first.notum"]:
            command(page, "previous tab")
            page.wait_for_function("name => document.title === name", arg=title)
        with page.expect_download() as pending:
            page.keyboard.press(modifier + "+s")
        assert pending.value.path().read_bytes() == b"Unsaved proof."
        assert page.evaluate("""async () => {
            const root = await navigator.storage.getDirectory();
            const file = await (await root.getFileHandle("first.notum")).getFile();
            return await file.text() === "Cold launch.";
        }""")
        assert not errors, errors
    finally:
        page.context.set_offline(False)
        page.close()
    print("App manifest, offline relaunch, file handling, drag and drop and unsaved tabs passed.")
