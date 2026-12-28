package dev.notum.android;

import static org.junit.Assert.*;
import static org.junit.Assume.assumeTrue;

import android.app.Instrumentation;
import android.app.UiAutomation;
import android.content.Intent;
import android.os.SystemClock;
import android.view.accessibility.AccessibilityNodeInfo;
import androidx.test.platform.app.InstrumentationRegistry;

import org.json.JSONObject;
import org.junit.Test;
import java.io.File;
import java.nio.file.Files;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.function.BooleanSupplier;

/** Run each checkpoint phase in its own instrumentation process on a disposable installation. */
public class SessionTest {
    private static final String TEXT = "# A draft with spaces\n\nΔ, 😀 and café";
    private final Instrumentation app = InstrumentationRegistry.getInstrumentation();
    private SourceEditor editor;
    private MainActivity activity;

    private void start() {
        activity = (MainActivity) app.startActivitySync(
                new Intent(app.getTargetContext(), MainActivity.class)
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        app.runOnMainSync(() -> editor = activity.findViewById(android.R.id.input));
    }

    @Test public void sharedTextOpensAnIndependentTab() {
        start();
        String shared = TEXT + " " + System.nanoTime();
        Intent incoming = new Intent(Intent.ACTION_SEND).setType("text/markdown")
                .putExtra(Intent.EXTRA_TEXT, shared);
        app.runOnMainSync(() -> activity.onNewIntent(incoming));
        await("shared text", () -> editor.isShown() && shared.contentEquals(editor.getText()));
        MainActivity.emit("shortcut", "previousTab");
        await("previous tab", () -> !editor.isShown() || !shared.contentEquals(editor.getText()));
        MainActivity.emit("shortcut", "nextTab");
        await("reopened import", () -> editor.isShown() && shared.contentEquals(editor.getText()));
    }

    private void await(String label, BooleanSupplier condition) {
        AtomicBoolean ready = new AtomicBoolean();
        long until = SystemClock.uptimeMillis() + 12000;
        while (SystemClock.uptimeMillis() < until) {
            app.runOnMainSync(() -> ready.set(condition.getAsBoolean()));
            if (ready.get()) return;
            SystemClock.sleep(60);
        }
        fail(label);
    }

    @Test public void processRecovery() throws Exception {
        String phase = InstrumentationRegistry.getArguments().getString("phase", "");
        assumeTrue(phase.equals("write") || phase.equals("read"));
        start();
        if (phase.equals("write")) {
            MainActivity.emit("shortcut", "new");
            await("new tab", () -> editor.isShown() && editor.length() == 0);
            app.runOnMainSync(() -> {
                editor.getText().insert(0, TEXT);
                editor.setSelection(TEXT.indexOf("Δ"), TEXT.length());
            });
            MainActivity.emit("shortcut", "split");
            await("split", () -> editor.getHeight() < editor.getRootView().getHeight() / 2);
            File root = app.getTargetContext().getNoBackupFilesDir();
            File file = new File(root, "workspace.json");
            for (int i=0; i<80; i++) {
                SystemClock.sleep(100);
                if (!file.exists()) continue;
                JSONObject doc = new JSONObject(new String(Files.readAllBytes(file.toPath()),
                        java.nio.charset.StandardCharsets.UTF_8)).getJSONObject("workspace");
                JSONObject active = doc.getJSONArray("tabs").getJSONObject(doc.getInt("active"));
                if (TEXT.equals(active.getString("source")) && "Split".equals(active.getString("mode"))
                        && new File(root, "editor-history").isDirectory()) {
                    assertEquals("", active.getString("saved"));
                    SystemClock.sleep(600);
                    return;
                }
            }
            fail("missing private checkpoint");
        } else {
            await("recovered text, split and selection", () -> editor.isShown()
                    && editor.getHeight() < editor.getRootView().getHeight() / 2
                    && TEXT.contentEquals(editor.getText())
                    && editor.getSelectionStart() == TEXT.indexOf("Δ") && editor.getSelectionEnd() == TEXT.length());
            app.runOnMainSync(() -> editor.command("undo", "", 0, 0));
            await("restored undo", () -> editor.length() == 0);
            app.runOnMainSync(() -> editor.command("redo", "", 0, 0));
            await("restored redo", () -> TEXT.contentEquals(editor.getText()));
        }
    }

    @Test public void virtualControlsCanSwitchToWriteMode() {
        UiAutomation ui = app.getUiAutomation();
        start();
        MainActivity.emit("shortcut", "read");
        await("Read mode", () -> !editor.isShown());
        long until = SystemClock.uptimeMillis() + 12000;
        while (SystemClock.uptimeMillis() < until) {
            AccessibilityNodeInfo root = ui.getRootInActiveWindow();
            if (root != null) {
                AccessibilityNodeInfo button = find(root, "Write");
                if (button != null) {
                    assertTrue(button.isClickable());
                    assertTrue(button.performAction(AccessibilityNodeInfo.ACTION_CLICK));
                    await("Write mode", () -> editor.isShown() && editor.getHeight() > 0);
                    return;
                }
            }
            SystemClock.sleep(100);
        }
        fail("Missing Write accessibility control");
    }

    private static AccessibilityNodeInfo find(AccessibilityNodeInfo node, String name) {
        if (name.equals(node.getContentDescription())) return node;
        for (int i=0; i<node.getChildCount(); i++) {
            AccessibilityNodeInfo child = node.getChild(i);
            if (child == null) continue;
            AccessibilityNodeInfo match = find(child, name);
            if (match != null) return match;
        }
        return null;
    }
}
