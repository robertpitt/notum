// One offline job per disposable worker. The only inputs are a separately
// provisioned local kit, the editable main.tex and its in-memory companions.
// No network, shell, filesystem, environment variables or imported JS.
const te = new TextEncoder();
const td = new TextDecoder();
const MiB = 1 << 20;
const engineHash = "3a6e2a5e3b48f9719a16a07755095d00211d784c12a812490e307bb65534dd6f";
const bibHash = "d7645283f3732e11dd2f8b185de01568e5efeaffd419858dc746bbe821c9e3ef";

async function checkedModule(bytes, expected) {
    if (!bytes || !crypto.subtle) throw Error("Use a secure local context with both TeX engines installed.");
    const hash = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
    const hex = Array.from(hash, b => b.toString(16).padStart(2, "0")).join("");
    if (hex !== expected) throw Error("The engine does not match this editor. Rebuild the local TeX kit.");
    return WebAssembly.compile(bytes);
}

function resources(kit) {
    if (!(kit instanceof Uint8Array) || kit.length > 96 * MiB ||
        td.decode(kit.subarray(0, 8)) !== "NOTUMTX1") throw Error("Choose a valid .notum-tex kit.");
    const view = new DataView(kit.buffer, kit.byteOffset, kit.byteLength);
    const files = new Map();
    for (let offset = 8; offset < kit.length;) {
        if (offset + 8 > kit.length) throw Error("Truncated TeX kit.");
        const length = view.getUint32(offset, true);
        const size = view.getUint32(offset + 4, true);
        offset += 8;
        if (!length || length > 255 || size > 32 * MiB ||
            offset + length + size > kit.length || files.size >= 4096) throw Error("Invalid kit entry.");
        const name = td.decode(kit.subarray(offset, offset + length));
        if (/[/\\:\0]/.test(name) || files.has(name)) throw Error("Invalid or duplicate kit path.");
        offset += length;
        files.set(name, kit.subarray(offset, offset + size));
        offset += size;
    }
    if (!files.has("latex.fmt")) throw Error("The TeX format is missing.");
    return files;
}

// The Rust-only adapter processes ordinary .aux, .bib and .bst files.
// Tectonic's shared native compression paths are intentionally unavailable.
function bibliography(module, files, aux, notes) {
    const unavailable = () => { throw Error("Compressed bibliographies are unsupported."); };
    const env = {
        deflate: unavailable, deflateEnd: unavailable, deflateInit2_: unavailable,
        inflate: unavailable, inflateEnd: unavailable, inflateInit2_: unavailable,
        inflateReset2: unavailable, zlibVersion: unavailable,
    };
    const x = new WebAssembly.Instance(module, { env }).exports;
    function add(name, data) {
        const label = te.encode(name);
        const p = x.reserve(data.length + label.length);
        if (!p) throw Error("Bibliography exceeds the 8 MiB file limit.");
        const memory = new Uint8Array(x.memory.buffer);
        memory.set(label, p);
        memory.set(data, p + label.length);
        if (!x.add_file(label.length)) throw Error("Invalid bibliography resource.");
    }
    // The pinned BibTeX adapter has a flat in-memory namespace. Bind only the
    // exporter's known split bibliography there. Keep TeX's actual auxiliary
    // output, chapter inputs, download paths and all other names unchanged.
    const split = "bibliography/references.bib";
    const alias = "notum-split-references";
    if (files.has(split)) {
        if (files.has(alias + ".bib")) throw Error("Conflicting split bibliography.");
        const input = td.decode(aux).replace(/^\\bibdata\{bibliography\/references\}$/gm, "\\bibdata{" + alias + "}");
        add("texput.aux", te.encode(input));
        add(alias + ".bib", files.get(split));
    } else {
        add("texput.aux", aux);
    }
    if (notes.length) add("texputNotes.bib", notes);
    for (const [name, data] of files) if (name !== split && /\.(bib|bst)$/.test(name)) add(name, data);
    const size = x.bibliography();
    if (!size) throw Error("BibTeX failed. Check citation keys, bibliography and locally installed style.");
    return new Uint8Array(x.memory.buffer, x.output(), size).slice();
}

function compile(module, files, source) {
    let x, diagnostics = "";
    const bytes = () => new Uint8Array(x.memory.buffer);
    const view = () => new DataView(x.memory.buffer);
    const write = (p, n) => view().setUint32(p, n, true);
    const empty = (a, b) => { write(a, 0); write(b, 0); return 0; };
    const exit = Symbol();
    const env = {
        __main_argc_argv: () => 0,
        hb_graphite2_face_get_gr_face: () => 0,
        emscripten_notify_memory_growth() {},
        emscripten_longjmp() {
            throw Error("TeX stopped. Check the source, required files and fonts.\n" + diagnostics.slice(-600));
        },
        __syscall_getcwd(p, size) {
            if (size < 2) return -34;
            bytes().set([47, 0], p);
            return 2;
        },
        __syscall_unlinkat: () => -2,
        __syscall_rmdir: () => -2,
    };
    for (const { name } of WebAssembly.Module.imports(module)) {
        if (name.startsWith("invoke_")) {
            env[name] = (index, ...args) => x.__indirect_function_table.get(index)(...args);
        }
    }
    const wasi = {
        args_sizes_get: empty, args_get: () => 0, environ_sizes_get: empty, environ_get: () => 0,
        proc_exit(code) { if (code) throw Error("TeX exited with status " + code); throw exit; },
        fd_close: () => 8, fd_read: () => 8, fd_seek: () => 8,
        fd_write(fd, iov, n, out) {
            let count = 0;
            for (let i = 0; i < n; i++) {
                const p = view().getUint32(iov + 8 * i, true);
                const size = view().getUint32(iov + 8 * i + 4, true);
                diagnostics = (diagnostics + td.decode(bytes().subarray(p, p + Math.min(size, 2048)))).slice(-2048);
                count += size;
            }
            write(out, count);
            return 0;
        },
        clock_time_get(id, precision, out) {
            view().setBigUint64(out, BigInt(Date.now()) * 1000000n, true);
            return 0;
        },
        random_get(p, n) { crypto.getRandomValues(bytes().subarray(p, p + n)); return 0; },
    };
    x = new WebAssembly.Instance(module, { env, wasi_snapshot_preview1: wasi }).exports;
    try { x._start(); } catch (error) { if (error !== exit) throw error; }
    function allocate(n) {
        const p = x.malloc(n || 1);
        if (!p) throw Error("TeX engine ran out of memory.");
        return p;
    }
    function input(data, use) {
        const ptr = allocate(data.length);
        bytes().set(data, ptr);
        try { return use(ptr, data.length); } finally { x.free(ptr); }
    }
    function output(name) {
        return input(te.encode(name), (p, n) => {
            const size = x.tectonic_get_output_size(p, n);
            if (!size) return new Uint8Array();
            if (size > 32 * MiB) throw Error("TeX output exceeds 32 MiB.");
            const ptr = allocate(size);
            x.tectonic_get_output(p, n, ptr, size);
            const result = bytes().slice(ptr, ptr + size);
            x.free(ptr);
            return result;
        });
    }
    for (const [name, data] of files) {
        input(te.encode(name), (p, n) => input(data, (d, len) => x.tectonic_add_file(p, n, d, len)));
    }
    input(source, (p, n) => x.tectonic_set_input(p, n));
    const code = x.tectonic_compile();
    const log = td.decode(output("texput.log"));
    const problem = log.match(/^!.*$/m);
    if (problem) {
        // Only attribute a line to an unambiguous, still-open generated input.
        // TeX uses parentheses for file nesting. Do not guess across a close.
        const before = log.slice(Math.max(0, problem.index - 2048), problem.index);
        const path = before.match(/\((chapters\/[\w-]+\.tex|preamble\.tex)\s[^()]*$/)?.[1];
        const line = log.slice(problem.index, problem.index + 512).match(/^l\.(\d+)\s/m)?.[1];
        const where = path && files.has(path) ? path + (line ? ":" + line : "") + " " : "";
        throw Error(where + problem[0]);
    }
    if (code) throw Error(diagnostics.slice(-600) || "TeX failed.");
    const pdf = output("texput.pdf");
    if (td.decode(pdf.subarray(0, 5)) !== "%PDF-" || !td.decode(pdf.slice(-128)).includes("%%EOF")) {
        throw Error("The PDF is incomplete. Check the locally installed fonts.");
    }
    return { pdf, log, aux: output("texput.aux"), notes: output("texputNotes.bib") };
}

async function typeset({ kit, source, files }) {
    const inputs = resources(kit);
    const engine = await checkedModule(inputs.get("engine.wasm"), engineHash);
    const bib = await checkedModule(inputs.get("bibtex.wasm"), bibHash);
    inputs.delete("engine.wasm");
    inputs.delete("bibtex.wasm");
    // API 8 probes extensionless input names before applying TeX suffixes.
    // Resolve metrics and text inputs before its automatic font fallback.
    for (const [name, data] of inputs) {
        const stem = name.slice(0, -4);
        if ((name.endsWith(".tfm") && !inputs.has(stem + ".vf")) ||
            (name.endsWith(".tex") && inputs.has(stem + ".otf"))) {
            inputs.set(stem, data);
        }
    }
    inputs.set("texput.log", new Uint8Array());
    const text = te.encode(source);
    if (text.length > 16 * MiB || files.length > 512) throw Error("TeX project too large.");
    let total = 0;
    for (const [path, data] of files) {
        if (!(data instanceof Uint8Array) || (total += data.length) > 32 * MiB ||
            !path || inputs.has(path) || path.split("/").some(part => !part || part.startsWith(".") || /[\\:\0]/.test(part))) {
            throw Error("Invalid or conflicting TeX companion " + path);
        }
        inputs.set(path, data);
    }
    let result = compile(engine, inputs, text);
    let bbl = new Uint8Array();
    if (td.decode(result.aux).includes("\\bibdata{")) {
        bbl = bibliography(bib, inputs, result.aux, result.notes);
        inputs.set("texput.bbl", bbl);
        inputs.set("texput.aux", result.aux);
        result = compile(engine, inputs, text);
    }
    if (/undefined (?:references|citations)|(?:citation|reference) .+ undefined|Missing character:/i.test(result.log)) {
        throw Error("Unresolved references, citations or missing characters. Check your sources and fonts.");
    }
    return { ...result, bbl };
}

self.onmessage = async ({ data }) => {
    try {
        const result = await typeset(data);
        self.postMessage(result, [result.pdf.buffer, result.aux.buffer, result.bbl.buffer]);
    } catch (error) {
        self.postMessage({ error: String(error) });
    }
};
