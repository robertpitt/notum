import { initSync, Compiler } from "./notum-editor.js";

let compiler;
self.onmessage = ({ data }) => {
    if (data.module) {
        initSync({ module: data.module });
        compiler = new Compiler();
        return;
    }
    try {
        self.postMessage({ output: compiler.update(data.source, data.markdown, data.files) });
    } catch (error) {
        self.postMessage({ error: String(error) });
    }
};
