// Media query lists stay live when hardware changes. Workers also import
// this module, but only the window renders controls.
const coarse = globalThis.matchMedia?.("(any-pointer: coarse)");
const fine = globalThis.matchMedia?.("(any-pointer: fine)");
export function coarse_pointer() {
    return coarse?.matches ?? false;
}

export function fine_pointer() {
    return fine?.matches ?? false;
}

// A scale of 1 asks GPUI whether the preview owns this point without zooming.
export function install_pinch(dispatch) {
    // Chromium and Firefox encode trackpad pinches as Ctrl+wheel. Claim
    // these before the canvas turns them into ordinary vertical scrolling.
    window.addEventListener("wheel", event => {
        if (!event.ctrlKey || !(event.target instanceof HTMLCanvasElement)) return;
        const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? innerHeight : 1;
        const scale = Math.exp(-event.deltaY * unit / 100);
        if (dispatch(event.offsetX, event.offsetY, scale)) {
            event.preventDefault();
            event.stopPropagation();
        }
    }, { capture: true, passive: false });

    // GPUI handles taps and single-finger scrolling. Once both fingers are
    // on the preview, cancel those pending touches so lifting cannot click
    // a link or move the caret. Synthetic cancels don't bubble back here.
    const touches = new Map();
    let pinching = false;
    // Store canvas coordinates during dispatch. offsetX/Y can change once
    // the browser has finished dispatching a pointer event.
    const position = event => ({ x: event.offsetX, y: event.offsetY });
    const span = (a, b) => Math.hypot(b.x - a.x, b.y - a.y);
    window.addEventListener("pointerdown", event => {
        if (event.pointerType !== "touch" || !(event.target instanceof HTMLCanvasElement)) return;
        touches.set(event.pointerId, position(event));
        if (!pinching && touches.size === 2) {
            pinching = [...touches.values()].every(p => dispatch(p.x, p.y, 1));
            if (!pinching) return;
            for (const id of touches.keys()) cancel(event.target, id);
        } else if (pinching) {
            cancel(event.target, event.pointerId);
        }
    });
    function cancel(canvas, pointerId) {
        canvas.dispatchEvent(new PointerEvent("pointercancel", { pointerId, pointerType: "touch" }));
    }
    window.addEventListener("pointermove", event => {
        const previous = touches.get(event.pointerId);
        if (!previous) return;
        const next = position(event);
        touches.set(event.pointerId, next);
        if (!pinching || touches.size !== 2) return;
        const [a, b] = touches.values();
        const before = span(previous, next === a ? b : a);
        const after = span(a, b);
        if (before > 0 && after > 0) {
            dispatch((a.x + b.x) / 2, (a.y + b.y) / 2, after / before);
        }
    });
    function release(event) {
        touches.delete(event.pointerId);
        if (touches.size === 0) pinching = false;
    }
    window.addEventListener("pointerup", release);
    window.addEventListener("pointercancel", release);
    window.addEventListener("blur", () => {
        touches.clear();
        pinching = false;
        lastScale = 0;
    });

    // Safari sends a cumulative scale for trackpad gestures. Touchscreen
    // Safari can also send these alongside the pointers handled above.
    let lastScale = 0;
    window.addEventListener("gesturestart", event => {
        lastScale = 0;
        if (touches.size || !dispatch(event.clientX, event.clientY, 1)) return;
        event.preventDefault();
        lastScale = event.scale;
    }, { passive: false });
    window.addEventListener("gesturechange", event => {
        if (!lastScale || touches.size || !(event.scale > 0)) return;
        event.preventDefault();
        dispatch(event.clientX, event.clientY, event.scale / lastScale);
        lastScale = event.scale;
    }, { passive: false });
    window.addEventListener("gestureend", () => { lastScale = 0; });
}

// One request in flight per compiler. Rust coalesces edits while we wait.
export function compiler(module) {
    const worker = new Worker(new URL("compiler.js", document.baseURI), { type: "module" });
    // Share compiled code across tabs without sharing mutable Wasm memory.
    worker.postMessage({ module });
    return worker;
}

export function compile(worker, source, markdown, files) {
    return new Promise((resolve, reject) => {
        worker.onmessage = ({ data }) => data.error ? reject(data.error) : resolve(data.output);
        worker.onerror = event => reject(event.message || "Could not start the compiler");
        worker.postMessage({ source, markdown, files });
    });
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
