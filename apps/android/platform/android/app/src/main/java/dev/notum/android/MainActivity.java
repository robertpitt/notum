package dev.notum.android;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Intent;
import android.os.Bundle;
import android.view.KeyEvent;
import android.view.View;
import android.widget.FrameLayout;
import android.view.MotionEvent;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;

public final class MainActivity extends Activity {
    static {
        System.loadLibrary("notum_android");
    }

    private SourceEditor editor;
    private Shortcuts shortcuts;
    private ArticleView article;
    private boolean dirty;

    static native void nativeEvent(String event, String value, String name, String source, int offset, int buffer);

    static void emit(String event, String value) {
        nativeEvent(event, value, "", "", 0, 0);
    }

    private native void nativeStart();
    private native void nativeResume();
    private native void nativePause();
    private native void nativeAttach(Surface surface, float density);
    private native void nativeDetach();
    private native boolean nativeTouch(int action, int actionIndex, int[] ids, float[] xs, float[] ys);

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        shortcuts = new Shortcuts(this);
        FrameLayout content = new FrameLayout(this);
        content.addView(new GpuiView());
        editor = new SourceEditor(this);
        editor.setId(android.R.id.input);
        editor.setVisibility(View.GONE);
        content.addView(editor);
        // Rust keeps a single GPUI application. Refresh its Activity on recreation.
        nativeStart();
        setContentView(content);
    }

    @Override
    protected void onResume() {
        super.onResume();
        nativeResume();
    }

    @Override
    protected void onPause() {
        editor.stopMotion();
        nativePause();
        super.onPause();
    }

    @Override
    protected void onDestroy() {
        if (article != null) article.dispose();
        super.onDestroy();
    }

    private void showArticle(float x, float y, float width, float height, byte[] html) {
        runOnUiThread(() -> {
            if (isDestroyed() || isFinishing()) return;
            if (article == null) {
                if (html.length == 0) return;
                article = new ArticleView(this);
                ((FrameLayout) editor.getParent()).addView(article);
            }
            article.place(x, y, width, height, html);
        });
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        if (event.isCtrlPressed() || event.isMetaPressed()) {
            String command = shortcuts.action(event);
            if (command != null) {
                if (event.getAction() == KeyEvent.ACTION_DOWN && event.getRepeatCount() == 0) {
                    emit("shortcut", command);
                }
                return true;
            }
        }
        return super.dispatchKeyEvent(event);
    }

    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        emit("back", "");
    }

    @Override
    protected void onActivityResult(int request, int result, Intent intent) {
        super.onActivityResult(request, result, intent);
        Documents.result(this, request, result, intent);
    }

    // GPUI calls these on the render thread. Never block it on the UI looper.
    private void leaveEditor() {
        runOnUiThread(() -> {
            if (!dirty) {
                finish();
                return;
            }
            new AlertDialog.Builder(this)
                    .setTitle("Leave Notum?")
                    .setMessage("Unsaved changes may be lost.")
                    .setNegativeButton("Keep editing", null)
                    .setPositiveButton("Leave", (dialog, which) -> finish())
                    .show();
        });
    }

    private void openDocument() {
        runOnUiThread(() -> Documents.open(this));
    }

    // Called on the Rust page worker. Only generated output reaches PdfRenderer.
    private PdfPreview openPdf(byte[] bytes) throws java.io.IOException {
        return new PdfPreview(getCacheDir(), bytes);
    }

    private void writeDocument(String uri, String name, String mime, byte[] data, byte[] expected) {
        runOnUiThread(() -> Documents.write(this, uri, name, mime, data, expected));
    }

    private String readSettings() {
        return getPreferences(MODE_PRIVATE).getString("editor", "");
    }

    private void writeSettings(String json) {
        getPreferences(MODE_PRIVATE).edit().putString("editor", json).apply();
    }

    private void setSource(String source, int buffer) {
        runOnUiThread(() -> {
            // A different tab must never retain the old DOM or scroll position.
            if (article != null) {
                article.dispose();
                ((FrameLayout) editor.getParent()).removeView(article);
                article = null;
            }
            editor.load(source, buffer);
        });
    }

    private void editorCommand(String action, String arg, int start, int end) {
        runOnUiThread(() -> {
            if ("shortcuts".equals(action)) shortcuts.show(this);
            else editor.command(action, arg, start, end);
        });
    }

    private void editorLayout(boolean visible, float top, float bottom, float width,
                              float fontSize, boolean dirty) {
        runOnUiThread(() -> {
            this.dirty = dirty;
            editor.place(visible, top, bottom, width, fontSize);
        });
    }

    private final class GpuiView extends SurfaceView implements SurfaceHolder.Callback {
        private int[] ids = new int[1];
        private float[] xs = new float[1];
        private float[] ys = new float[1];

        GpuiView() {
            super(MainActivity.this);
            getHolder().addCallback(this);
        }

        @Override
        public void surfaceCreated(SurfaceHolder holder) {
            nativeAttach(holder.getSurface(), getResources().getDisplayMetrics().density);
        }

        @Override
        public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
            // gpui-mobile treats a repeated native window as a resize.
            nativeAttach(holder.getSurface(), getResources().getDisplayMetrics().density);
        }

        @Override
        public void surfaceDestroyed(SurfaceHolder holder) {
            // Wait for the render thread to stop using this surface before returning.
            nativeDetach();
        }

        @Override
        public boolean onTouchEvent(MotionEvent event) {
            int count = event.getPointerCount();
            if (count != ids.length) {
                ids = new int[count];
                xs = new float[count];
                ys = new float[count];
            }
            // GPUI expects physical pixels relative to this surface, including on cancel.
            for (int i = 0; i < count; i++) {
                ids[i] = event.getPointerId(i);
                xs[i] = event.getX(i);
                ys[i] = event.getY(i);
            }
            return nativeTouch(event.getActionMasked(), event.getActionIndex(), ids, xs, ys);
        }
    }
}
