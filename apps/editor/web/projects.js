// Browser dialogs, offline storage and downloads. Rust validates every
// project path and asset and owns the portable format on all platforms.
import { download } from "./bridge.js";

const text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

function element(tag, value) {
    const item = document.createElement(tag);
    if (value !== undefined) item.textContent = value;
    return item;
}

function choice(label, options) {
    const select = element("select");
    select.setAttribute("aria-label", label);
    for (const [value, caption] of options) select.add(new Option(caption, value));
    return select;
}

// Native dialogs supply keyboard and screen-reader access outside the canvas.
// Titles, paths, manuscript text and errors are always plain text.
async function promptUser(title, content, accept, extra) {
    const dialog = element("dialog");
    dialog.className = "project";
    dialog.setAttribute("aria-label", title);
    const actions = element("footer");
    for (const action of [extra, accept !== "OK" && "Cancel", accept].filter(Boolean)) {
        const button = element("button", action);
        button.onclick = () => {
            if (action === accept) {
                for (const input of dialog.querySelectorAll("input:enabled, select:enabled")) {
                    if (!input.reportValidity()) return;
                }
            }
            dialog.close(action);
        };
        actions.append(button);
    }
    dialog.append(element("h2", title), ...content, actions);
    for (const type of ["keydown", "keyup", "input", "paste", "copy", "cut"]) {
        dialog.addEventListener(type, event => event.stopPropagation());
    }
    document.body.append(dialog);
    try {
        const closed = new Promise(resolve => dialog.onclose = () => resolve(dialog.returnValue));
        dialog.showModal();
        return await closed;
    } finally {
        dialog.remove();
    }
}

export function rejected(reason) {
    return promptUser("Unable to open project", [element("pre", reason)], "OK");
}

async function folderSelection(files, maxBytes, maxFiles) {
    const entries = [];
    const roots = [];
    for (const file of files) {
        const path = file.webkitRelativePath.split("/").slice(1);
        if (!path.length || path.some(part => part.startsWith("."))) continue;
        const name = path.join("/");
        if (path.length === 1 && (name.endsWith(".notum") || /\.(md|markdown)$/i.test(name))) roots.push(name);
        const font = /^fonts\/project-[A-Za-z0-9_-]{1,56}\/(?:(?:regular|bold|italic|math)\.otf|LICENSE\.txt|permit\.json)$/.test(name);
        if (/\.(notum|csv|bib|png|svg)$/.test(name) || font ||
            (path.length === 1 && name.endsWith(".settings.json"))) entries.push([name, file]);
    }
    if (!roots.length) throw Error("Choose a folder with a top-level Notum or Markdown manuscript.");
    roots.sort();
    const root = choice("Root manuscript", roots.map(name => [name, name]));
    if (roots.includes("main.notum")) root.value = "main.notum";
    const list = element("details");
    list.append(element("summary", "Select companion files"));
    const boxes = entries.map(([name, file]) => {
        const box = element("input");
        box.type = "checkbox";
        box.checked = true;
        const label = element("label");
        label.append(box, document.createTextNode(" " + name + " (" + file.size + " bytes)"));
        list.append(label);
        return box;
    });
    root.onchange = () => boxes.forEach((box, i) => {
        const name = entries[i][0];
        if (name.endsWith(".settings.json")) {
            box.checked = name === root.value + ".settings.json";
            box.parentElement.hidden = !box.checked;
            return;
        }
        box.disabled = name === root.value;
        if (box.disabled) box.checked = true;
    });
    root.onchange();
    const explanation = element("p", "Choose the root and its dependencies. Notum opens a local snapshot. Hidden files and unsupported formats are skipped. The original folder stays untouched.");
    if (await promptUser("Open project folder", [explanation, root, list], "Open") !== "Open") return null;
    const selected = entries.filter((_, i) => boxes[i].checked);
    if (!/\.notum$/.test(root.value)) {
        const file = files.find(f => f.webkitRelativePath.split("/").length === 2 && f.name === root.value);
        selected.push([root.value, file]);
    }
    if (selected.length > maxFiles || selected.reduce((sum, [, file]) => sum + file.size, 0) > maxBytes) {
        throw Error("Select at most 128 project files totalling at most 32 MiB.");
    }
    const result = [];
    for (const [name, file] of selected) result.push([name, new Uint8Array(await file.arrayBuffer())]);
    return { root: root.value, entries: result };
}

export async function pick(folder, limit, packageLimit, maxBytes, maxFiles) {
    const input = element("input");
    input.type = "file";
    if (folder) {
        if (!("webkitdirectory" in input)) throw Error("Folder selection unavailable. Open a .notum-project file.");
        input.webkitdirectory = true;
    } else {
        input.accept = ".notum,.md,.markdown,.notum-project";
    }
    const files = await new Promise(resolve => {
        input.onchange = () => resolve([...input.files]);
        input.oncancel = () => resolve([]);
        input.click();
    });
    if (!files.length) return null;
    if (folder) return folderSelection(files, maxBytes, maxFiles);
    const [file] = files;
    if (file.name.endsWith(".notum-project")) {
        if (file.size > packageLimit) throw Error("Project exceeds the package size limit.");
        return { payload: new Uint8Array(await file.arrayBuffer()) };
    }
    return readSource(file, limit);
}

async function readSource(file, limit) {
    if (file.size > limit) throw Error("Source exceeds 16 MiB.");
    if (!/\.(notum|md|markdown)$/i.test(file.name)) throw Error("Choose a Notum or Markdown file.");
    const bytes = await file.arrayBuffer();
    try {
        return { root: file.name, standalone: text.decode(bytes) };
    } catch {
        throw Error("The manuscript must be UTF-8 text.");
    }
}

// The editor owns its tabs, including unsaved drafts. A file launch imports
// an independent snapshot through the same Rust path as Open. Never retain
// the OS handle, ask for write access or navigate an existing client.
export function install_file_imports(dispatch, limit) {
    let pending = Promise.resolve();
    function enqueue(files) {
        pending = pending.then(async () => {
            for (const item of files) {
                try {
                    if (!/\.notum$/i.test(item.name)) throw Error("Choose a .notum file.");
                    const file = item.kind === "file" ? await item.getFile() : item;
                    dispatch(await readSource(file, limit));
                } catch (error) {
                    await rejected(String(error.message ?? error));
                }
            }
        });
    }
    window.launchQueue?.setConsumer(({ files }) => {
        if (files?.length) enqueue(files);
    });
    const hint = document.getElementById("drop-hint");
    window.addEventListener("dragover", event => {
        if (!event.dataTransfer?.types.includes("Files")) return;
        event.dataTransfer.dropEffect = "copy";
        hint.hidden = false;
    }, true);
    window.addEventListener("dragleave", event => {
        if (!event.relatedTarget) hint.hidden = true;
    }, true);
    window.addEventListener("drop", event => {
        hint.hidden = true;
        if (!event.dataTransfer?.types.includes("Files")) return;
        event.stopImmediatePropagation();
        // DataTransfer is protected as soon as this event returns.
        enqueue(Array.from(event.dataTransfer.files));
    }, true);

    // Installing the app caches the shell only. Saving a project offline
    // remains a separate, explicit choice in both standalone and web modes.
    const cacheApp = () => install().catch(error => promptUser("Offline setup failed", [
        element("p", error.message + " Reopen Notum while online to retry.")
    ], "OK"));
    window.addEventListener("appinstalled", cacheApp, { once: true });
    if (matchMedia("(display-mode: standalone)").matches || navigator.standalone) cacheApp();
}

export async function edit(entries) {
    const options = entries.flatMap(([path], i) => /\.(notum|csv|bib|settings\.json)$/.test(path) ? [[i, path]] : []);
    if (!options.length) throw Error("Open a project containing a chapter, bibliography, CSV or settings file.");
    const select = choice("Project file", options);
    const editor = element("textarea");
    editor.spellcheck = false;
    editor.setAttribute("aria-label", "Project file contents");
    let original;
    function load() {
        editor.value = text.decode(entries[select.value][1]);
        original = editor.value;
    }
    select.onchange = load;
    editor.oninput = () => select.disabled = original !== editor.value;
    load();
    const status = element("p", "Changes apply to this tab only. Download the project to transfer your edits.");
    if (await promptUser("Edit project file", [status, select, editor], "Apply") !== "Apply" || original === editor.value) return null;
    const entry = entries[select.value];
    const crlf = text.decode(entry[1]).includes("\r\n");
    entry[1] = new TextEncoder().encode(crlf ? editor.value.replaceAll("\n", "\r\n") : editor.value);
    return entries;
}

export async function share(filename, included, omitted, bytes) {
    const content = [element("p", "Check that you may share these source files and assets."), element("pre", included)];
    if (omitted) content.push(element("p", "Unused files left out"), element("pre", omitted));
    if (await promptUser("Download project", content, "Download") !== "Download") return false;
    download(filename, bytes);
    return true;
}

// Keep different apps on the same host independent, including Pages deployments.
const scope = () => new URL(".", location.href);
const stores = ["heads", "bundles", "drafts"];

async function install() {
    if (!navigator.serviceWorker) throw Error("Offline use needs HTTPS or localhost.");
    const base = scope();
    const current = await navigator.serviceWorker.getRegistration(base);
    const workerURL = new URL("offline.js", base);
    if (current?.scope === base.href && current.active) {
        if (current.active.scriptURL !== workerURL.href) throw Error("Another application controls this offline scope.");
        return;
    }
    const registration = await navigator.serviceWorker.register(workerURL, { scope: base });
    const worker = registration.installing || registration.waiting || registration.active;
    if (!worker) throw Error("Offline installer unavailable.");
    await new Promise((resolve, reject) => {
        function changed() {
            if (worker.state !== "activated" && worker.state !== "redundant") return;
            worker.removeEventListener("statechange", changed);
            if (worker.state === "activated") resolve();
            else reject(Error("Unable to cache the editor. Check storage and reconnect."));
        }
        // Saving a project can race with installation of the app itself.
        worker.addEventListener("statechange", changed);
        changed();
    });
}

async function transact(mode, operation) {
    const db = await new Promise((resolve, reject) => {
        const request = indexedDB.open("notum:" + scope().pathname, 1);
        request.onupgradeneeded = () => {
            for (const name of stores) request.result.createObjectStore(name);
        };
        request.onsuccess = () => resolve(request.result);
        request.onerror = () => reject(request.error);
    });
    try {
        return await new Promise((resolve, reject) => {
            const tx = db.transaction(stores, mode);
            const result = operation(...stores.map(name => tx.objectStore(name)));
            tx.oncomplete = () => resolve(result());
            tx.onabort = () => reject(tx.error || Error("Offline storage transaction failed."));
        });
    } finally {
        db.close();
    }
}

export async function store(previous, name, source, bundle) {
    if (!previous) await install();
    // The version check and all writes share one serializable transaction.
    // A stale tab forks its own bundle even if the old copy has been removed.
    const saved = await transact("readwrite", (heads, bundles, drafts) => {
        let next;
        function save(current) {
            const fork = previous && previous.version !== current?.version;
            const id = !previous || fork ? crypto.randomUUID() : previous.id;
            const head = { id, name, conflict: !!(fork || current?.conflict), time: Date.now(), version: crypto.randomUUID() };
            const payload = bundle || previous.payload;
            heads.put(head, id);
            if (bundle || fork) bundles.put(payload, id);
            drafts.put(source, id);
            next = { ...head, payload, fork };
        }
        if (previous) {
            const query = heads.get(previous.id);
            query.onsuccess = () => save(query.result);
        } else {
            save();
        }
        return () => next;
    });
    document.getElementById("storage").textContent = saved.fork
        ? "Saved a separate offline conflict copy." : "Saved offline.";
    if (saved.fork) {
        await promptUser("Both copies preserved", [
            element("p", "The offline project changed in another tab or was removed. Your edits are in a new conflict copy. Open offline project to compare versions.")
        ], "OK");
    }
    return saved;
}

export async function restore() {
    const rows = await transact("readonly", heads => {
        const query = heads.getAll();
        return () => query.result;
    });
    if (!rows.length) throw Error("No offline projects yet. Choose Save project offline first.");
    rows.sort((a, b) => b.time - a.time);
    const select = choice("Offline project", rows.map(row => [row.id,
        row.name + (row.conflict ? " (conflict copy)" : "") + " · " + new Date(row.time).toLocaleString()]));
    const result = await promptUser("Open offline project", [
        element("p", "Offline copies are local to this browser. Download a project before clearing site data."), select,
    ], "Open", "Remove");
    const id = select.value;
    if (result === "Remove") {
        if (await promptUser("Remove this offline copy?", [element("p", select.selectedOptions[0].text)], "Remove") !== "Remove") return null;
        const removed = await transact("readwrite", (heads, bundles, drafts) => {
            const query = heads.get(id);
            let ok = false;
            query.onsuccess = () => {
                if (query.result?.version === rows.find(row => row.id === id)?.version) {
                    for (const store of [heads, bundles, drafts]) store.delete(id);
                    ok = true;
                }
            };
            return () => ok;
        });
        if (!removed) throw Error("Project changed. Reopen the list before removing it.");
        return null;
    }
    if (result !== "Open") return null;
    const selection = await transact("readonly", (heads, bundles, drafts) => {
        const head = heads.get(id);
        const bundle = bundles.get(id);
        const draft = drafts.get(id);
        return () => ({ copy: { ...head.result, payload: bundle.result }, payload: bundle.result, draft: draft.result });
    });
    if (!selection.copy.version || !selection.payload || typeof selection.draft !== "string") {
        throw Error("Offline copy unavailable. Reopen the list.");
    }
    return selection;
}

async function readProfile(input) {
    if (!input || input.disabled) return undefined;
    const [file] = input.files;
    if (file.size > (16 << 20)) throw Error("ICC profiles cannot exceed 16 MiB.");
    return new Uint8Array(await file.arrayBuffer());
}

export async function review(json) {
    const settings = JSON.parse(json);
    const content = [
        element("p", "Check the requested outputs before building. Review the resulting files before sharing."),
        element("pre", JSON.stringify(settings, null, 2)),
    ];
    function profile(hash, caption) {
        if (!hash) return;
        const label = element("label", caption);
        const input = element("input");
        input.type = "file";
        input.accept = ".icc,.icm";
        input.required = true;
        label.append(input);
        content.push(label);
        return input;
    }
    const rgb = profile(settings.rgb_sha256, "RGB colour profile");
    const printer = profile(settings.printer_sha256, "Printer CMYK profile");
    if (await promptUser("Build from project settings", content, "Build") !== "Build") return null;
    return { rgb: await readProfile(rgb), cmyk: await readProfile(printer) };
}

export async function profile() {
    const type = choice("PDF profile", [
        ["ua1", "PDF/UA-1 candidate"],
        ["a2u", "PDF/A-2u candidate"],
        ["press", "PDF/X-4 candidate · printer proof"],
    ]);
    const note = element("p");
    const content = [type, note];
    function field(caption, kind = "text") {
        const label = element("label", caption);
        const input = element("input");
        input.required = true;
        input.type = kind;
        if (kind === "file") input.accept = ".icc,.icm";
        if (kind === "text") input.pattern = ".*\\S.*";
        label.append(input);
        content.push(label);
        return input;
    }
    const title = field("Document title");
    const rgb = field("RGB colour profile", "file");
    const cmyk = field("Printer CMYK profile", "file");
    const condition = field("Printing condition");
    const bleed = field("Bleed in millimetres", "number");
    bleed.min = "0.001";
    bleed.step = "any";
    type.onchange = () => {
        const press = type.value === "press";
        for (const input of [rgb, cmyk, condition, bleed]) {
            input.disabled = input === rgb ? type.value === "ua1" : !press;
            input.parentElement.hidden = input.disabled;
        }
        note.textContent = {
            ua1: "Run independent validation and a human screen reader review before distribution. Check reading order, descriptions and mathematics.",
            a2u: "Supply an approved RGB profile. Verify archival compliance, fonts and Unicode extraction independently.",
            press: "The artwork must already include bleed. Run independent PDF/X-4 preflight and review a physical proof with your printer before use.",
        }[type.value];
    };
    type.onchange();
    if (await promptUser("Export PDF profile", content, "Download") !== "Download") return null;
    return {
        kind: type.value, title: title.value, condition: condition.value, bleed: bleed.valueAsNumber,
        rgb: await readProfile(rgb), cmyk: await readProfile(cmyk),
    };
}

// Keep the selected file handle in this page only. The kit is never included
// in a document transfer, recovery database, application cache or download.
let engineKit;
export async function choose_template(names, selected, split) {
    const templates = choice("LaTeX template", names.split("\n").map(name => [name, name]));
    templates.value = selected;
    const chapters = element("input");
    chapters.type = "checkbox";
    chapters.checked = split;
    const option = element("label");
    option.append(chapters, " Split into chapter files");
    const input = element("input");
    input.type = "file";
    input.accept = ".notum-tex";
    input.required = !engineKit;
    const label = element("label", engineKit ? "Replace local TeX kit" : "Local TeX kit");
    label.append(input);
    const parts = [
        element("p", "Edit a LaTeX copy without changing your manuscript. Split projects keep the preamble and chapters in separate editable files."),
        templates, option, label,
        element("p", "Use your own trusted .notum-tex kit. The offline worker runs XeTeX, BibTeX and the PDF converter locally. Large projects may exceed browser memory."),
    ];
    if (engineKit) parts.push(element("p", "Current kit · " + engineKit.name));
    if (await promptUser("Compile LaTeX offline", parts, "Edit copy") !== "Edit copy") return null;
    const file = input.files[0] || engineKit;
    if (file.size > (96 << 20)) throw Error("TeX kit exceeds 96 MiB.");
    engineKit = file;
    return [templates.value, chapters.checked];
}

export async function edit_tex(project, template) {
    const dialog = element("dialog");
    dialog.className = "project typeset";
    dialog.setAttribute("aria-label", "Edit LaTeX");
    const source = element("textarea");
    const paths = project.paths();
    const files = choice("LaTeX file", paths.map(path => [path, path]));
    const saved = new Map();
    const changed = new Set();
    const positions = new Map();
    let active = "main.tex";
    let pending = false;
    source.spellcheck = false;
    function show(path) {
        const contents = project.source(path);
        source.value = contents;
        source.setAttribute("aria-label", path);
        const [start, end, scroll] = positions.get(path) || [0, 0, 0];
        source.setSelectionRange(start, end);
        source.scrollTop = scroll;
        active = path;
        if (!saved.has(path)) saved.set(path, source.value);
    }
    function flush() {
        if (pending) project.replace(active, source.value);
        pending = false;
    }
    show(active);
    const status = element("p", "Edit the source or compile it as exported.");
    status.setAttribute("role", "status");
    const detail = element("details");
    const logs = element("pre", project.warnings());
    detail.append(element("summary", "Export notes and build log"), logs);
    const actions = element("footer");
    const close = element("button", "Close");
    const archive = element("button", "Download project");
    const pdf = element("button", "Download PDF");
    const run = element("button", "Compile");
    actions.append(close, archive, pdf, run);
    dialog.append(element("h2", (paths.length > 1 ? "LaTeX" : active) + " · " + template));
    if (paths.length > 1) dialog.append(files);
    dialog.append(source, status, detail, actions);
    for (const type of ["keydown", "keyup", "input", "paste", "copy", "cut"]) {
        dialog.addEventListener(type, event => event.stopPropagation());
    }
    let output, worker, timeout;
    function stop() {
        clearTimeout(timeout);
        worker?.terminate();
        worker = undefined;
        run.textContent = "Compile";
        source.readOnly = false;
        files.disabled = false;
    }
    function invalidate() {
        output = undefined;
        pdf.disabled = true;
    }
    function fail(reason) {
        stop();
        invalidate();
        status.textContent = String(reason);
    }
    function leave() {
        if (!changed.size || confirm("Discard edits to this LaTeX copy?")) dialog.close();
    }
    function protect(event) {
        if (changed.size) {
            event.preventDefault();
            event.returnValue = true;
        }
    }
    dialog.oncancel = event => { event.preventDefault(); leave(); };
    close.onclick = leave;
    files.onchange = () => {
        try {
            flush();
            positions.set(active, [source.selectionStart, source.selectionEnd, source.scrollTop]);
            show(files.value);
        } catch (error) {
            files.value = active;
            status.textContent = String(error);
        }
    };
    source.oninput = () => {
        if (worker) stop();
        invalidate();
        pending = true;
        const dirty = saved.get(active) !== source.value;
        if (dirty !== changed.has(active)) {
            if (dirty) changed.add(active);
            else changed.delete(active);
            files.selectedOptions[0].textContent = active + (dirty ? " *" : "");
        }
        status.textContent = (changed.size ? changed.size + (changed.size === 1 ? " file changed. " : " files changed. ") : "") +
            "Compile again for a new PDF.";
        logs.textContent = project.warnings();
    };
    archive.onclick = () => {
        try {
            flush();
            download(template + ".zip", project.archive());
            saved.clear();
            saved.set(active, source.value);
            changed.clear();
            for (const option of files.options) option.textContent = option.value;
            status.textContent = "Project download requested. Verify your copy before closing.";
        } catch (error) { status.textContent = String(error); }
    };
    pdf.onclick = () => {
        if (output) download(template + ".pdf", output);
    };
    invalidate();
    run.onclick = async () => {
        if (worker) return fail("Compilation cancelled.");
        invalidate();
        source.readOnly = true;
        files.disabled = true;
        run.textContent = "Cancel build";
        status.textContent = "Compiling locally…";
        let current;
        try {
            flush();
            current = new Worker(new URL("tex-worker.js", document.baseURI));
            worker = current;
            timeout = setTimeout(() => fail("Compilation exceeded two minutes."), 120000);
            current.onerror = event => {
                if (worker === current) fail(event.message || "The TeX worker stopped.");
            };
            current.onmessageerror = () => {
                if (worker === current) fail("Could not receive the local TeX proof.");
            };
            current.onmessage = ({ data }) => {
                if (worker !== current) return;
                if (data.error) return fail(data.error);
                stop();
                output = data.pdf;
                pdf.disabled = false;
                logs.textContent = project.warnings() + "\n\n" + data.log;
                status.textContent = /warning:|overfull/i.test(data.log)
                    ? "PDF ready. Review warnings in the build log."
                    : "PDF ready. Check the layout before submission.";
            };
            const kit = new Uint8Array(await engineKit.arrayBuffer());
            if (worker !== current) return;
            const companions = project.companions();
            current.postMessage({ kit, source: project.source("main.tex"), files: companions },
                [kit.buffer, ...companions.map(([, data]) => data.buffer)]);
        } catch (error) { if (dialog.open && worker === current) fail(error); }
    };
    document.body.append(dialog);
    try {
        const closed = new Promise(resolve => dialog.onclose = () => resolve(null));
        dialog.showModal();
        window.addEventListener("beforeunload", protect);
        await closed;
    } finally {
        window.removeEventListener("beforeunload", protect);
        stop();
        dialog.remove();
        project.free();
    }
}

export async function versions(limit) {
    const fields = ["Common base", "Local version", "Incoming version"].map(caption => {
        const label = element("label", caption);
        const input = element("input");
        input.type = "file";
        input.required = true;
        input.accept = ".notum-project";
        label.append(input);
        return label;
    });
    const note = element("p", "Select the original shared project and both edited copies. Use the actual common base. Matching names alone cannot establish project history.");
    if (await promptUser("Compare project changes", [note, ...fields], "Compare") !== "Compare") return null;
    const selected = fields.map(field => field.querySelector("input").files[0]);
    if (selected.some(file => file.size > limit)) throw Error("A selected transfer exceeds the project size limit.");
    return Promise.all(selected.map(async file => new Uint8Array(await file.arrayBuffer())));
}

export async function resolve(summary, conflicts) {
    const rows = conflicts.map(name => {
        const label = element("label", name);
        const select = choice("Choice for " + name, [
            ["", "Choose a version…"], ["local", "Keep local"], ["incoming", "Keep incoming"],
        ]);
        select.required = true;
        label.append(select);
        return label;
    });
    const note = element("p", "One-sided edits are kept. Choose the entire file for each conflict. The merged download leaves all three originals unchanged.");
    const content = [note, element("pre", summary || "No changes"), ...rows];
    if (await promptUser("Review changes", content, "Download merged project") !== "Download merged project") return null;
    return JSON.stringify(Object.fromEntries(conflicts.map((name, i) =>
        [name, rows[i].querySelector("select").value === "incoming"])));
}

// One render worker per request so Cancel can interrupt a long manuscript.
// The second click downloads only a completed archive, with a fresh gesture.
export async function export_images(module, name, pages, png) {
    const dialog = element("dialog");
    dialog.className = "project";
    dialog.setAttribute("aria-label", "All pages");
    const heading = element("h2", name);
    const status = element("p", "Preparing " + pages.length + (png ? " PNG" : " SVG") +
        " files. The ZIP can contain up to 64 MiB.");
    status.setAttribute("role", "status");
    const actions = element("footer");
    const cancel = element("button", "Cancel");
    const save = element("button", "Download ZIP");
    save.disabled = true;
    actions.append(cancel, save);
    dialog.append(heading, status, actions);
    for (const type of ["keydown", "keyup"]) {
        dialog.addEventListener(type, event => event.stopPropagation());
    }
    cancel.onclick = () => dialog.close();
    const worker = new Worker(new URL("raster.js", document.baseURI), { type: "module" });
    document.body.append(dialog);
    try {
        dialog.showModal();
        return await new Promise((resolve, reject) => {
            dialog.onclose = () => resolve(false);
            worker.onerror = event => reject(event.message || "Cannot start the image renderer.");
            worker.onmessage = ({ data }) => {
                worker.terminate();
                if (data.error) return reject(data.error);
                if (!(data.archive instanceof Uint8Array)) return reject("Missing image ZIP.");
                status.textContent = "All " + pages.length + " pages are ready in document order.";
                save.disabled = false;
                save.onclick = () => {
                    try {
                        download(name, data.archive);
                        resolve(true);
                    } catch (error) { reject(error); }
                };
            };
            worker.postMessage({ module });
            worker.postMessage({ pages, png });
        });
    } finally {
        worker.terminate();
        if (dialog.open) dialog.close();
        dialog.remove();
    }
}
