// Exercise the untrusted ZIP boundary on both mobile hosts' shared bridge.
// The device checks separately run the actual worker and both engine modules.
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {runInNewContext} from "node:vm";

const script = readFileSync(new URL("../Notum/TeXBridge.js", import.meta.url), "utf8");
const archive = readFileSync(process.argv[2]);

function inspect(bytes) {
    // The first input stops at ZIP inspection. No DOM, network, or worker.
    const bridge = runInNewContext(script + "\nmobileTeX", {atob, TextDecoder, clearTimeout});
    for (let index = 0; index < bytes.length; index += 251) {
        assert(bridge.push(bytes.subarray(index, index + 251).toString("base64")));
    }
    return [bridge.finish(), bridge.status()];
}

assert.deepEqual(inspect(archive), [true, "0"]);
const end = archive.length - 22;
const center = archive.readUInt32LE(end + 16);
const payload = 30 + archive.readUInt16LE(26) + archive.readUInt16LE(28);
for (const corrupt of [
    bytes => bytes.subarray(0, -1),
    bytes => { bytes[payload] ^= 0x10; return bytes; },
    bytes => { bytes[center + 46] ^= 1; return bytes; },
    bytes => { bytes.writeUInt32LE(0xffffffff, center + 42); return bytes; },
    bytes => { bytes[8] = bytes[center + 10] = 8; return bytes; },
    bytes => { bytes[6] = bytes[center + 8] = 1; return bytes; },
    bytes => { bytes[6] = bytes[center + 8] = 8; return bytes; },
    bytes => { bytes.writeUInt16LE(514, end + 10); return bytes; },
    bytes => { bytes.writeUInt32LE(0xffffffff, center + 20); return bytes; },
]) {
    const [accepted, status] = inspect(corrupt(Buffer.from(archive)));
    assert.equal(accepted, false);
    assert.match(status, /^!/);
}
console.log("Mobile TeX ZIP reader passed one clean and nine malformed inputs.");

// Worker transport failures must not leave a partial or stale proof to save.
// A test double drives error delivery only. Real typesetting runs on device.
function session() {
    let worker;
    class Worker {
        constructor() { worker = this; }
        terminate() { this.terminated = true; }
        postMessage() {}
    }
    const bridge = runInNewContext(script + "\nmobileTeX", {
        Worker, Blob, URL, TextDecoder, Uint8Array, setTimeout, clearTimeout, atob, btoa,
        document: {getElementById: () => ({textContent: ""})},
    });
    assert(bridge.push(archive.toString("base64")));
    assert(bridge.finish());
    assert(bridge.push("eA=="));
    assert(bridge.finish());
    return {worker, bridge};
}

const valid = {
    pdf: new TextEncoder().encode("%PDF-1.7\n%%EOF\n"),
    log: "", aux: new Uint8Array(), bbl: new Uint8Array(),
};
for (const interrupt of [
    ({bridge}) => bridge.stop(),
    ({worker}) => worker.onerror({}),
    ({worker}) => worker.onmessageerror(),
    ({worker}) => worker.onmessage({data: {error: "No kit"}}),
    ({worker}) => worker.onmessage({data: {...valid, log: null}}),
    ({worker}) => worker.onmessage({data: {...valid, pdf: valid.pdf.subarray(0, 8)}}),
]) {
    const current = session();
    interrupt(current);
    const {worker, bridge} = current;
    assert(worker.terminated);
    const failure = bridge.status();
    assert.match(failure, /^!/);
    worker.onmessage({data: valid});
    assert.equal(bridge.status(), failure);
    assert.equal(bridge.part(0), "");
    assert(!bridge.report());
}
console.log("Six cancellation, transport, kit and incomplete-result cases rejected late output.");
