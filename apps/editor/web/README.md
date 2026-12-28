# Run the Notum browser editor

Extract the entire ZIP. From the folder containing this README and the
`notum` directory, start a local server with Python 3.

```sh
python3 -m http.server 8080 --bind 127.0.0.1 --directory notum
```

On Windows, you can use `py -3` in place of `python3`.
Open [Notum on localhost](http://127.0.0.1:8080/) in a desktop browser
with WebGPU or WebGL2. The editor opens the documentation first.
Opening `index.html` directly from disk will prevent the browser from
loading the editor. Press Ctrl+C in the terminal to stop the server.

To self-host, serve the contents of `notum/` over HTTPS. Keep the directory
structure intact and serve `.wasm` files as `application/wasm`. The folder
named after the release commit contains the runtime and third-party notices.
