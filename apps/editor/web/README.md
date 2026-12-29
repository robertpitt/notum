# Run the Notum browser editor

Extract the entire ZIP. From the folder containing this README and the
`notum` directory, start a local server with Python 3.

```sh
python3 -m http.server 8080 --bind 127.0.0.1 --directory notum
```

On Windows, you can use `py -3` in place of `python3`.
Open [Notum on localhost](http://127.0.0.1:8080/) in a browser
with WebGPU or WebGL2. The editor opens the handbook first. Select **?** to open it again or return to its tab.

## Open a document

Drag a `.notum` file into the editor or choose **Open**. Each file opens in a
new tab, keeping any unsaved edits in the other tabs. Use UTF-8 text up to
16 MiB. For a document with images or other local files, choose **Open project
folder** and select the folder containing the manuscript and its assets.

Choose **Read** to turn pages, **Write** to edit the source or **Split** to see
both. Saving downloads a copy. Keep the download before closing the tab.
The original file stays unchanged.

Narrow windows stack the source and preview. Touch screens use larger buttons,
wrap source lines and place editing actions below the document. Page and zoom
controls float inside the preview in Split and Read. Pinch over the preview
on a touchscreen or trackpad to zoom the page. Tap the zoom percentage
to fit the page width again. Open **…**
for **Open**, page controls and other commands that do not fit in the toolbar.
The title opens the document switcher. In **Read**, use the expand icon to
hide controls for a paginated document. Press Escape or use the close button
to return to **Read**.

## Install and work offline

On HTTPS or localhost, choose **Install Notum** in a supported browser.
Stay connected while the app opens for the first time so it can cache the
editor. On a Chromebook, select a `.notum` file in **Files**, choose
**Open with** and select **Notum**. Allow file handling if prompted. If your
browser or school policy does not offer this option, drag the file from
**Files** into the editor or use **Open**.

Installation caches the editor only. To keep a project in this browser, choose
**Save project offline**. Return to it with **Open offline project**. Keep a
separate download of important work. Clearing site data or running low on
device storage can remove browser copies.

## Hosting

Opening `index.html` directly from disk will prevent the browser from
loading the editor. Press Ctrl+C in the terminal to stop the server.

To self-host, serve the contents of `notum/` over HTTPS. Keep the directory
structure intact and serve `.wasm` files as `application/wasm` and
`.webmanifest` files as `application/manifest+json`. The folder
named after the release commit contains the runtime and third-party notices.
