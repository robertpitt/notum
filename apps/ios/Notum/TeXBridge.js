// Embedded by both mobile hosts. Only these fixed operations are exposed;
// neither the selected source nor the kit is evaluated as JavaScript.
"use strict";
const mobileTeX = (() => {
    const MiB = 1 << 20;
    let chunks = [], size = 0, project, worker, timer, pdf, error, report;
    const utf8 = new TextDecoder("utf-8", {fatal: true});

    function fail(message) {
        if (error) return;
        error = String(message || "Local TeX failed.").slice(0, 1200);
        worker?.terminate();
        clearTimeout(timer);
        chunks = [];
        project = pdf = report = null;
    }

    function check(ok, message = "Choose a Notum LaTeX ZIP with uncompressed files.") {
        if (!ok) throw Error(message);
    }

    // Accept only bounded, ordinary STORE archives. Match local headers to
    // the central directory and check the stored bytes without extraction.
    function readZip(raw) {
        const view = new DataView(raw.buffer);
        const u32 = offset => view.getUint32(offset, true);
        const u16 = offset => view.getUint16(offset, true);
        const end = raw.length - 22;
        check(end > 0 && u32(end) === 0x06054b50 && u16(end + 20) === 0 && u32(end + 4) === 0);
        const count = u16(end + 10);
        let center = u32(end + 16);
        check(count > 0 && count <= 513 && count === u16(end + 8) && center + u32(end + 12) === end);
        const entries = new Map();
        const crcTable = Uint32Array.from({length: 256}, (_, index) => {
            for (let i = 0; i < 8; i++) index = (index >>> 1) ^ ((index & 1) ? 0xedb88320 : 0);
            return index;
        });
        let local = 0;
        for (let i = 0; i < count; i++) {
            check(u32(center) === 0x02014b50 && u32(center + 42) === local && u32(local) === 0x04034b50);
            const flags = u16(center + 8), size = u32(center + 20), length = u16(center + 28);
            check(!(flags & ~0x800) && u16(local + 6) === flags && u16(center + 10) === 0 && u16(local + 8) === 0);
            check(size === u32(center + 24) && size === u32(local + 18) && size === u32(local + 22));
            check(length > 0 && length <= 1024 && length === u16(local + 26));
            const name = utf8.decode(raw.subarray(local + 30, local + 30 + length));
            check(name === utf8.decode(raw.subarray(center + 46, center + 46 + length)) && !entries.has(name));
            check(name.split("/").every(part => part && !part.startsWith(".") && !/[\\:\0]/.test(part)),
                  "Invalid TeX companion path.");
            const start = local + 30 + length + u16(local + 28);
            check(start + size <= u32(end + 16));
            const bytes = raw.subarray(start, start + size);
            let crc = 0xffffffff;
            for (let j = 0; j < bytes.length; j++) crc = crcTable[(crc ^ bytes[j]) & 255] ^ (crc >>> 8);
            check(((~crc) >>> 0) === u32(local + 14) && u32(local + 14) === u32(center + 16),
                  "Damaged TeX companion.");
            entries.set(name, bytes);
            local = start + size;
            center += 46 + length + u16(center + 30) + u16(center + 32);
        }
        check(center === end && local === u32(end + 16));
        const main = entries.get("main.tex");
        check(main && main.length > 0 && main.length <= 16 * MiB, "The ZIP needs nonempty main.tex up to 16 MiB.");
        entries.delete("main.tex");
        return {source: utf8.decode(main), files: [...entries]};
    }

    return {
        push(base64) {
            check(!worker && !error);
            const data = atob(base64);
            size += data.length;
            check(size <= (project ? 96 : 32) * MiB, "Input is too large.");
            const bytes = new Uint8Array(data.length);
            for (let i = 0; i < data.length; i++) bytes[i] = data.charCodeAt(i);
            chunks.push(bytes);
            return true;
        },
        finish() {
            try {
                check(!worker && !error && size, "Select a nonempty TeX input.");
                const bytes = new Uint8Array(size);
                let offset = 0;
                for (const chunk of chunks) {
                    bytes.set(chunk, offset);
                    offset += chunk.length;
                }
                size = 0;
                chunks = [];
                if (!project) {
                    project = readZip(bytes);
                    return true;
                }
                const url = URL.createObjectURL(new Blob([document.getElementById("engine").textContent],
                                                         {type: "text/javascript"}));
                try { worker = new Worker(url); } finally { URL.revokeObjectURL(url); }
                timer = setTimeout(() => fail("Local TeX timed out."), 60000);
                worker.onerror = event => fail(event.message || "Local TeX unavailable on this device.");
                worker.onmessageerror = () => fail("Could not receive the local TeX proof.");
                worker.onmessage = ({data}) => {
                    if (error || pdf) return;
                    if (!data) return fail("No response from local TeX.");
                    if (data.error) return fail(data.error);
                    if (typeof data.log !== "string" || !(data.aux instanceof Uint8Array) ||
                        !(data.bbl instanceof Uint8Array)) return fail("Incomplete TeX diagnostics.");
                    if (!(data.pdf instanceof Uint8Array) || data.pdf.length > 32 * MiB ||
                        String.fromCharCode(...data.pdf.subarray(0, 5)) !== "%PDF-" ||
                        !new TextDecoder().decode(data.pdf.subarray(-128)).includes("%%EOF")) return fail("Invalid TeX output.");
                    // A compact, in-memory proof summary. Never write source,
                    // auxiliary files or logs into the recipient's project.
                    const lines = data.log.split(/\r?\n/);
                    const aux = new TextDecoder().decode(data.aux);
                    const bbl = new TextDecoder().decode(data.bbl);
                    const fields = pattern => [...aux.matchAll(pattern)].slice(0, 1024).map(m => m[1].slice(0, 512));
                    const messages = pattern => [...new Set(lines.filter(s => pattern.test(s)))].slice(0, 50).map(s => s.slice(0, 512));
                    report = JSON.stringify({
                        labels: fields(/\\newlabel\{([^}]+)\}/g),
                        citations: fields(/\\citation\{([^}]+)\}/g),
                        bibliography: bbl.slice(0, 16384),
                        issues: messages(/^!|Overfull \\[hv]box|Missing character:|undefined (?:citations|references)|(?:citation|reference) .+ undefined/i),
                        warnings: messages(/Warning:|Underfull \\[hv]box/i),
                    });
                    pdf = data.pdf;
                    worker.terminate();
                    clearTimeout(timer);
                };
                worker.postMessage({...project, kit: bytes}, [bytes.buffer]);
                project = null;
            } catch (e) { fail(e); }
            return !error;
        },
        report() { return report; },
        status() { return error ? "!" + error : pdf ? String(pdf.length) : "0"; },
        part(start) {
            if (!pdf || error || !Number.isInteger(start) || start < 0 || start >= pdf.length) return "";
            const end = Math.min(start + 192 * 1024, pdf.length);
            let data = "";
            for (let i = start; i < end; i += 8192) {
                data += String.fromCharCode(...pdf.subarray(i, Math.min(i + 8192, end)));
            }
            return btoa(data);
        },
        stop() { fail("Cancelled"); }
    };
})();
