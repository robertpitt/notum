package dev.notum.android;

import static org.junit.Assert.*;

import android.app.Instrumentation;
import android.content.Intent;
import android.os.SystemClock;
import android.text.Layout;
import android.text.SpannableStringBuilder;
import android.text.StaticLayout;
import android.text.TextPaint;
import android.text.style.CharacterStyle;
import android.text.style.ReplacementSpan;
import android.view.KeyEvent;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;

import androidx.test.platform.app.InstrumentationRegistry;

import org.junit.Test;

import java.util.concurrent.atomic.AtomicBoolean;
import java.util.function.BooleanSupplier;

public class SourceEditorTest {
    private final Instrumentation app = InstrumentationRegistry.getInstrumentation();
    private MainActivity activity;
    private SourceEditor editor;

    private Layout layout(CharSequence text) {
        TextPaint paint = new TextPaint();
        paint.setTextSize(26);
        return StaticLayout.Builder.obtain(text, 0, text.length(), paint, 800)
                .setLineSpacing(0, 1.14f).build();
    }

    @Test public void foldedLinesDisappearWithoutChangingRawTextOrOffsets() {
        String source = "A\nB\nC\nD";
        SpannableStringBuilder text = new SpannableStringBuilder(source);
        int[] starts = {0, 2, 4, 6};
        SourceFolds folds = new SourceFolds();
        folds.parse(new int[]{0, 2, -1});
        int original = layout(text).getHeight();
        folds.toggle(text, starts, 0);
        assertEquals(source, text.toString());
        assertTrue(layout(text).getHeight() <= layout("A\nD").getHeight() + 1);
        assertEquals("D", text.subSequence(starts[3], text.length()).toString());
        folds.reveal(text, starts[1]);
        assertEquals(original, layout(text).getHeight());
        assertFalse(folds.folded(0));
    }

    @Test public void foldImeAndUndoSurviveTabSwitches() {
        activity = (MainActivity) app.startActivitySync(
                new Intent(app.getTargetContext(), MainActivity.class)
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        app.runOnMainSync(() -> editor = activity.findViewById(android.R.id.input));
        key(KeyEvent.KEYCODE_3);
        await("Read mode", () -> !editor.isShown());
        key(KeyEvent.KEYCODE_N);
        await("Fresh tab", () -> editor.isShown() && editor.length() == 0);
        String original = "@title {\n  Hello 😀\n}\nAfter";
        app.runOnMainSync(() -> {
            editor.getText().insert(0, original);
            editor.setSelection(0);
            assertNotNull(editor.getCustomSelectionActionModeCallback());
        });
        await("Syntax ready", () -> editor.getText().getSpans(0, 6, CharacterStyle.class).length != 0);
        app.runOnMainSync(() -> {
            editor.command("fold", "", 0, 0);
            assertEquals(1, editor.getText().getSpans(0, original.length(), ReplacementSpan.class).length);
            assertEquals(original, editor.getText().toString());
            editor.command("unfoldAll", "", 0, 0);
            editor.requestFocus();
            editor.setSelection(editor.length());
            InputConnection connection = editor.onCreateInputConnection(new EditorInfo());
            assertNotNull(connection);
            assertTrue(connection.commitText("!", 1));
            editor.setSelection(1, 6);
        });
        String changed = original + "!";
        await("IME commit", () -> changed.equals(editor.getText().toString()));
        key(KeyEvent.KEYCODE_N);
        await("Second tab", () -> editor.isShown() && editor.length() == 0);
        app.runOnMainSync(() -> assertFalse(editor.onTextContextMenuItem(android.R.id.undo)));
        key(KeyEvent.KEYCODE_W);
        await("First tab selection", () -> changed.equals(editor.getText().toString())
                && editor.getSelectionStart() == 1 && editor.getSelectionEnd() == 6);
        app.runOnMainSync(() -> {
            assertTrue(editor.onTextContextMenuItem(android.R.id.undo));
            assertEquals(original, editor.getText().toString());
            assertTrue(editor.onTextContextMenuItem(android.R.id.redo));
            assertEquals(changed, editor.getText().toString());
            assertEquals(1, editor.getSelectionStart());
            assertEquals(6, editor.getSelectionEnd());
            editor.getText().clear();
        });
        key(KeyEvent.KEYCODE_W);
        await("Back to initial document", () -> !editor.isShown());
    }

    private void key(int code) {
        app.runOnMainSync(() -> {
            long t = SystemClock.uptimeMillis();
            assertTrue(activity.dispatchKeyEvent(new KeyEvent(t, t, KeyEvent.ACTION_DOWN,
                    code, 0, KeyEvent.META_CTRL_ON)));
            activity.dispatchKeyEvent(new KeyEvent(t, t, KeyEvent.ACTION_UP, code, 0, KeyEvent.META_CTRL_ON));
        });
    }

    private void await(String name, BooleanSupplier check) {
        AtomicBoolean done = new AtomicBoolean();
        long deadline = SystemClock.uptimeMillis() + 10000;
        while (SystemClock.uptimeMillis() < deadline) {
            app.runOnMainSync(() -> done.set(check.getAsBoolean()));
            if (done.get()) return;
            SystemClock.sleep(60);
        }
        fail(name + " timed out");
    }
}
