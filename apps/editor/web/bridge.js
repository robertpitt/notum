// One request in flight per compiler. Rust coalesces edits while we wait.
export function compiler(module) {
    const worker = new Worker(new URL("compiler.js", document.baseURI), { type: "module" });
    // Share compiled code across tabs without sharing mutable Wasm memory.
    worker.postMessage({ module });
    return worker;
}

export function compile(worker, source, markdown) {
    return new Promise((resolve, reject) => {
        worker.onmessage = ({ data }) => data.error ? reject(data.error) : resolve(data.output);
        worker.onerror = event => reject(event.message || "Could not start the compiler");
        worker.postMessage({ source, markdown });
    });
}

export async function pick(limit) {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = ".notum,.md,.markdown";
    const file = await new Promise(resolve => {
        input.onchange = () => resolve(input.files[0]);
        input.oncancel = () => resolve(null);
        input.click();
    });
    if (!file) return null;
    if (!/\.(notum|md|markdown)$/i.test(file.name)) throw Error("Choose a Notum or Markdown file");
    if (file.size > limit) throw Error("Source exceeds 16 MiB");
    const text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(await file.arrayBuffer());
    return JSON.stringify([file.name, text]);
}

export function download(name, bytes) {
    const link = document.createElement("a");
    link.href = URL.createObjectURL(new Blob([bytes], { type: "application/octet-stream" }));
    link.download = name;
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 30000);
}

function warn(event) {
    event.preventDefault();
    event.returnValue = true;
}

export function unsaved(dirty) {
    if (dirty) window.addEventListener("beforeunload", warn);
    else window.removeEventListener("beforeunload", warn);
}

// Share a single Wasm instance across previews. Each preview submits only its
// next page, so a fast scroll cannot queue an entire manuscript here.
let painter;
let tail = Promise.resolve();
export function raster(module, svg, width, height, png) {
    const job = tail.then(() => new Promise((resolve, reject) => {
        if (!painter) {
            painter = new Worker(new URL("raster.js", document.baseURI), { type: "module" });
            painter.postMessage({ module });
        }
        painter.onmessage = ({ data }) => data.error ? reject(data.error) : resolve(data.pixels);
        painter.onerror = event => {
            painter.terminate();
            painter = undefined;
            reject(event.message || "Could not start the page renderer");
        };
        painter.postMessage({ svg, width, height, png });
    }));
    tail = job.then(() => {}, () => {});
    return job;
}
