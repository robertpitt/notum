package dev.notum.android;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Intent;
import android.graphics.Rect;
import android.os.Bundle;
import android.view.KeyEvent;
import android.view.View;
import android.widget.FrameLayout;
import androidx.core.util.Consumer;
import androidx.window.java.layout.WindowInfoTrackerCallbackAdapter;
import androidx.window.layout.DisplayFeature;
import androidx.window.layout.FoldingFeature;
import androidx.window.layout.WindowInfoTracker;
import androidx.window.layout.WindowLayoutInfo;
import dev.gpui.android.GpuiSurfaceView;

public final class MainActivity extends Activity {
    static {
        System.loadLibrary("notum_android");
    }

    private final MemberDialog member = new MemberDialog(this);
    private final MergeDialog merge = new MergeDialog(this);
    private final TeXDialog tex = new TeXDialog(this);
    private SourceEditor editor;
    private Shortcuts shortcuts;
    private ArticleView article;
    // GPUI and the editor keep their active tab through Activity recreation.
    private static long activeTab;
    private boolean dirty;

    boolean hasUnsavedChanges() { return dirty; }

    static native void nativeEvent(String event, String value, String name, String source);
    static native void nativeImportProject(int descriptor, String storage, String key);

    static void emit(String event, String value) {
        nativeEvent(event, value, "", "");
    }

    private native void nativeStart();
    private GpuiSurfaceView surface;
    private AccessibleControls controls;
    private WindowInfoTrackerCallbackAdapter windows;
    private final Consumer<WindowLayoutInfo> onLayout = this::foldChanged;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        GpuiSurfaceView.preferHighRefresh(getWindow());
        shortcuts = new Shortcuts(this);
        FrameLayout content = new FrameLayout(this);
        content.setMotionEventSplittingEnabled(false);
        surface = new GpuiSurfaceView(this);
        content.addView(surface);
        controls = new AccessibleControls(surface);
        editor = new SourceEditor(this);
        editor.setId(android.R.id.input);
        editor.setVisibility(View.GONE);
        content.addView(editor);
        // Rust keeps a single GPUI application. Refresh its Activity on recreation.
        nativeStart();
        setContentView(content);
        windows = new WindowInfoTrackerCallbackAdapter(WindowInfoTracker.getOrCreate(this));
        Documents.attach(this, content, state == null ? getIntent() : null);
    }

    @Override protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        Documents.receive(this, intent);
    }

    @Override protected void onStart() {
        super.onStart();
        controls.start();
        windows.addWindowLayoutInfoListener(this, this::runOnUiThread, onLayout);
    }

    @Override protected void onStop() {
        windows.removeWindowLayoutInfoListener(onLayout);
        controls.stop();
        super.onStop();
    }

    private void foldChanged(WindowLayoutInfo layout) {
        for (DisplayFeature feature : layout.getDisplayFeatures()) {
            if (!(feature instanceof FoldingFeature) || !((FoldingFeature) feature).isSeparating()) continue;
            Rect rect = new Rect(feature.getBounds());
            int[] location = new int[2];
            surface.getLocationInWindow(location);
            rect.offset(-location[0], -location[1]);
            float d = getResources().getDisplayMetrics().density;
            emit("hinge", "[" + rect.left/d + "," + rect.top/d + "," + rect.right/d + "," + rect.bottom/d + "]");
            return;
        }
        emit("hinge", "");
    }

    private void accessibleControls(String snapshot) {
        runOnUiThread(() -> controls.update(snapshot));
    }

    @Override
    protected void onResume() {
        super.onResume();
        surface.setResumed(true);
        emit("textScale", Float.toString(getResources().getConfiguration().fontScale));
        emit("resume", "");
    }

    @Override
    protected void onPause() {
        editor.saveForRecreation();
        if (article != null) article.remember();
        emit("checkpoint", "");
        editor.stopMotion();
        surface.setResumed(false);
        super.onPause();
    }

    @Override
    protected void onDestroy() {
        member.dispose();
        merge.dispose();
        tex.dispose();
        if (article != null) article.dispose();
        super.onDestroy();
    }

    private void showArticle(float x, float y, float width, float height, byte[] html) {
        runOnUiThread(() -> {
            if (isDestroyed() || isFinishing()) return;
            if (article == null) {
                if (html.length == 0) return;
                article = new ArticleView(this, activeTab);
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
        if (!merge.result(request, result, intent) && !tex.result(request, result, intent)
                && !Publication.result(this, request, result, intent)) {
            Documents.result(this, request, result, intent);
        }
    }

    // GPUI calls these on the render thread. Never block it on the UI looper.
    private void leaveEditor() {
        runOnUiThread(() -> {
            if (!hasUnsavedChanges()) {
                finish();
                return;
            }
            new AlertDialog.Builder(this)
                    .setTitle("Leave Notum?")
                    .setMessage("Your draft is stored on this device. Save to update the original file.")
                    .setNegativeButton("Keep editing", null)
                    .setPositiveButton("Leave", (dialog, which) -> finish())
                    .show();
        });
    }

    private void openDocument() {
        runOnUiThread(() -> Documents.open(this));
    }

    private void editMember(byte[] archive) {
        runOnUiThread(() -> member.choose(archive));
    }

    private void publication(String type, String request) {
        if ("tex".equals(type)) runOnUiThread(tex::start);
        else if ("merge".equals(type)) runOnUiThread(merge::start);
        else runOnUiThread(() -> Publication.ask(this, type, request));
    }

    private void openProject() {
        runOnUiThread(() -> Documents.openProject(this));
    }

    private String projectPath(String uri) {
        return Documents.projectPath(this, uri);
    }

    private void checkExternal(long tabId, String uri, byte[] expected) {
        Documents.checkExternal(this, tabId, uri, expected);
    }

    private String recoveryPath() {
        return getNoBackupFilesDir().getAbsolutePath();
    }

    private void forgetTab(long id) {
        runOnUiThread(() -> {
            SourceEditor.forget(id);
            if (activeTab == id && article != null) {
                article.dispose();
                ((FrameLayout) editor.getParent()).removeView(article);
                article = null;
            }
            ArticleView.forget(this, id);
        });
    }

    private void retainTabs(long[] ids) {
        runOnUiThread(() -> SourceEditor.retain(ids));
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

    private void setSource(String source, int buffer, long id, int cursorByte) {
        runOnUiThread(() -> {
            // A different tab must never retain the old DOM or scroll position.
            if (article != null) {
                article.dispose();
                ((FrameLayout) editor.getParent()).removeView(article);
                article = null;
            }
            activeTab = id;
            editor.load(source, buffer, id, cursorByte);
        });
    }

    private void editorCommand(String action, String arg, int start, int end) {
        runOnUiThread(() -> {
            if ("shortcuts".equals(action)) shortcuts.show(this);
            else editor.command(action, arg, start, end);
        });
    }

    private void editorLayout(boolean visible, float left, float top, float bottom, float width,
                              float fontSize, boolean dirty) {
        runOnUiThread(() -> {
            this.dirty = dirty;
            editor.place(visible, left, top, bottom, width, fontSize);
        });
    }
}
