import { image_archive, initSync, raster_page } from "./notum-editor.js";

self.onmessage = ({ data }) => {
    if (data.module) {
        initSync({ module: data.module });
        return;
    }
    try {
        if (data.pages) {
            const archive = image_archive(data.pages, data.png);
            self.postMessage({ archive }, [archive.buffer]);
            return;
        }
        const pixels = raster_page(data.svg, data.width, data.height, data.png);
        self.postMessage({ pixels }, [pixels[2].buffer]);
    } catch (error) {
        self.postMessage({ error: String(error) });
    }
};
