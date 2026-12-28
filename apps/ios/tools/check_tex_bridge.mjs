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
