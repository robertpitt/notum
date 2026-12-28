package dev.notum.android;

import android.content.Context;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.util.Base64;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;

import org.json.JSONTokener;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** A single local, explicitly requested proof. No JS interfaces or network. */
final class OfflineTeX {
    interface Completion { void finish(byte[] proof, String error); }

    private static final ExecutorService IO = Executors.newSingleThreadExecutor();
    private final Handler main = new Handler(Looper.getMainLooper());
    private final WebView view;
    private final Uri[] inputs;
    private final Completion completion;
    private InputStream stream; // Access only on IO
    private int index, count;
    private boolean closed;
    private String report;

    String report() { return report; }
    private final Runnable timeout = () -> finish(null, "Local TeX timed out.");

    OfflineTeX(Context context, Uri project, Uri kit, Completion completion) {
        this.completion = completion;
        inputs = new Uri[] { project, kit };
        view = new WebView(context);
        WebSettings settings = view.getSettings();
        settings.setBlockNetworkLoads(true);
        settings.setAllowContentAccess(false);
        settings.setAllowFileAccess(false);
        settings.setCacheMode(WebSettings.LOAD_NO_CACHE);
        settings.setJavaScriptEnabled(true);
        view.setWebViewClient(new WebViewClient() {
            private boolean started;
            @Override public void onPageFinished(WebView web, String url) {
                if (started || closed) return;
                started = true;
                sendNext();
            }
            @Override public boolean onRenderProcessGone(WebView web, RenderProcessGoneDetail detail) {
                // Never call stopLoading or evaluateJavascript on a dead renderer.
                finish(null, "The local TeX renderer stopped. Close other apps and try again.", true);
                return true;
            }
        });
        main.postDelayed(timeout, 120000);
        try {
            String html = "<!doctype html><meta charset='utf-8'>"
                    + "<meta http-equiv='Content-Security-Policy' content=\"default-src 'none'; "
                    + "script-src 'unsafe-inline' 'wasm-unsafe-eval' blob:; worker-src blob:\">"
                    + "<script id='engine' type='text/plain'>" + asset(context, "tex-worker.js") + "</script>"
                    + "<script>" + asset(context, "TeXBridge.js") + "</script>";
            view.loadDataWithBaseURL("https://notum.invalid/", html, "text/html", "UTF-8", null);
        } catch (IOException ex) {
            main.post(() -> finish(null, "The local TeX worker is missing."));
        }
    }

    private static String asset(Context context, String name) throws IOException {
        try (InputStream file = context.getAssets().open(name)) {
            ByteArrayOutputStream bytes = new ByteArrayOutputStream();
            byte[] buffer = new byte[8192];
            int count;
            while ((count = file.read(buffer)) != -1) bytes.write(buffer, 0, count);
            return new String(bytes.toByteArray(), StandardCharsets.UTF_8);
        }
    }

    private void closeStream() {
        if (stream != null) {
            try { stream.close(); } catch (IOException ignored) {}
            stream = null;
        }
    }

    void cancel() { finish(null, "Cancelled"); }

    private void finish(byte[] proof, String message) {
        finish(proof, message, false);
    }

    private void finish(byte[] proof, String message, boolean rendererGone) {
        if (closed) return;
        closed = true;
        main.removeCallbacks(timeout);
        IO.execute(this::closeStream);
        if (!rendererGone) view.stopLoading();
        view.destroy();
        completion.finish(proof, message);
    }

    // Send one bounded chunk at a time, waiting for acknowledgement. The
    // archive and the kit never need a full second copy on the Java heap.
    private void sendNext() {
        if (closed) return;
        Context context = view.getContext().getApplicationContext();
        IO.execute(() -> {
            try {
                if (stream == null) stream = context.getContentResolver().openInputStream(inputs[index]);
                if (stream == null) throw new IOException("Could not read the selected file.");
                byte[] data = new byte[384 << 10];
                int size = stream.read(data);
                if (size < 0) {
                    closeStream();
                    main.post(this::inputComplete);
                    return;
                }
                int limit = index == 0 ? 32 : 96;
                count += size;
                if (size == 0 || count > (limit << 20)) throw new IOException("Check the " + limit + " MiB input limit.");
                String chunk = Base64.encodeToString(data, 0, size, Base64.NO_WRAP);
                main.post(() -> {
                    if (!closed) view.evaluateJavascript("mobileTeX.push('" + chunk + "')", result -> {
                        if ("true".equals(result)) sendNext();
                        else finish(null, "Could not load the TeX inputs.");
                    });
                });
            } catch (IOException | RuntimeException ex) {
                main.post(() -> finish(null, "Cannot read TeX input. " + ex.getMessage()));
            }
        });
    }

    private void inputComplete() {
        if (closed) return;
        count = 0;
        index++;
        view.evaluateJavascript("mobileTeX.finish()", result -> {
            if ("true".equals(result) && index < inputs.length) sendNext();
            else status();
        });
    }

    private void status() {
        if (closed) return;
        view.evaluateJavascript("mobileTeX.status()", result -> {
            if (closed) return;
            try {
                String text = (String) new JSONTokener(result).nextValue();
                if (text.startsWith("!")) {
                    finish(null, text.substring(1));
                    return;
                }
                int length = Integer.parseInt(text);
                if (length < 0 || length > (32 << 20)) throw new IOException("Unexpected proof size.");
                if (length == 0) main.postDelayed(this::status, 150);
                else view.evaluateJavascript("mobileTeX.report()", raw -> {
                    if (closed) return;
                    try {
                        report = (String) new JSONTokener(raw).nextValue();
                        receive(new byte[length], 0);
                    } catch (Exception ex) {
                        finish(null, "Missing TeX diagnostics.");
                    }
                });
            } catch (Exception ex) {
                finish(null, "Invalid response from local TeX.");
            }
        });
    }

    private void receive(byte[] pdf, int offset) {
        if (closed) return;
        view.evaluateJavascript("mobileTeX.part(" + offset + ")", result -> {
            if (closed) return;
            try {
                byte[] bytes = Base64.decode((String) new JSONTokener(result).nextValue(), Base64.NO_WRAP);
                if (bytes.length == 0) throw new IOException("Empty response.");
                System.arraycopy(bytes, 0, pdf, offset, bytes.length);
                int next = offset + bytes.length;
                if (next == pdf.length) finish(pdf, null);
                else receive(pdf, next);
            } catch (Exception ex) {
                finish(null, "Incomplete TeX proof.");
            }
        });
    }
}
