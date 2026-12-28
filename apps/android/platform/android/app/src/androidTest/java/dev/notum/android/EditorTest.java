package dev.notum.android;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;
import static org.junit.Assume.assumeTrue;

import android.accessibilityservice.AccessibilityServiceInfo;
import android.app.Activity;
import android.app.Instrumentation;
import android.app.UiAutomation;
import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Intent;
import android.content.IntentFilter;
import android.net.Uri;
import android.os.Build;
import android.os.SystemClock;
import android.provider.MediaStore;
import android.text.TextPaint;
import android.text.style.CharacterStyle;
import android.text.style.UpdateAppearance;
import android.view.InputDevice;
import android.view.accessibility.AccessibilityNodeInfo;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.webkit.MimeTypeMap;

import androidx.test.platform.app.InstrumentationRegistry;

import org.junit.Test;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.BooleanSupplier;
import java.util.zip.ZipInputStream;

/** Exercise native input, JNI events, GPUI dispatch and the real Android document streams. */
public class EditorTest {
    private final Instrumentation app = InstrumentationRegistry.getInstrumentation();
    private MainActivity activity;
    private SourceEditor editor;

    @Test
    public void readIllustrationAndEquation() {
        UiAutomation automation = app.getUiAutomation();
        AccessibilityServiceInfo info = automation.getServiceInfo();
        int originalFlags = info.flags;
        try {
            info.flags |= AccessibilityServiceInfo.FLAG_REQUEST_TOUCH_EXPLORATION_MODE;
            automation.setServiceInfo(info);
            activity = (MainActivity) app.startActivitySync(
                    new Intent(app.getTargetContext(), MainActivity.class)
                            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
            app.runOnMainSync(() -> editor = activity.findViewById(android.R.id.input));
            control("Actions", true);
            control("New document", true);
            control("New blank document", true);
            await("New document", () -> editor.isShown() && editor.length() == 0);
            String source = "Intro $x_i$ here.\n"
                    + "@draw(alt: \"Red & green paths\") {\n"
                    + "@canvas(width: 160, height: 100)\n@path(\"M 10 10 Q 20 60 50 50\")\n}\n"
                    + "@equation { x_i^2 = \\frac{\\sqrt{a}}{b+1} }\nDone.\n@pagebreak\nAnother page.";
            String first = "Page 1 of 2. Intro x subscript i end subscript here. Figure. Red & green paths "
                    + "Equation (1) x subscript i superscript 2 end scripts equals fraction numerator "
                    + "square root of a end root denominator b plus 1 end fraction End equation. Done.";
            app.runOnMainSync(() -> editor.getText().insert(0, source));
            control("Read", true);
            awaitReading(first);
            control("Next page", true);
            awaitReading("Page 2 of 2. Another page.");
            control("Previous page", true);
            awaitReading(first);
            control("Split", true);
            await("Split source", editor::isShown);
            app.runOnMainSync(() -> editor.getText().replace(0, editor.length(), "@equation {"));
            control("1 issue", false);
            awaitReading(null);
            String edit = source.replace("Red & green", "Blue").replace("b+1", "c-3");
            app.runOnMainSync(() -> editor.getText().replace(0, editor.length(), edit));
            awaitReading(first.replace("Red & green", "Blue").replace("b plus 1", "c minus 3"));
        } finally {
            info.flags = originalFlags;
            automation.setServiceInfo(info);
        }
    }

    private void awaitReading(String expected) {
        long deadline = SystemClock.uptimeMillis() + 15000;
        String actual = null;
        do {
            AccessibilityNodeInfo root = app.getUiAutomation().getRootInActiveWindow();
            if (root != null && activity.getPackageName().contentEquals(String.valueOf(root.getPackageName()))) {
                actual = pageReading(root);
                if (java.util.Objects.equals(expected, actual)) return;
            }
            SystemClock.sleep(100);
        } while (SystemClock.uptimeMillis() < deadline);
        fail("Expected page reading " + expected + ", last observed " + actual);
    }

    private String pageReading(AccessibilityNodeInfo node) {
        if (node == null) return null;
        if (node.isVisibleToUser() && !node.isClickable()
                && "android.widget.TextView".contentEquals(String.valueOf(node.getClassName()))
                && String.valueOf(node.getText()).startsWith("Page ")) return node.getText().toString();
        for (int i = 0; i < node.getChildCount(); i++) {
            String label = pageReading(node.getChild(i));
            if (label != null) return label;
        }
        return null;
    }

    @Test
    public void exportAllPages() throws Exception {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q);
        app.getUiAutomation();
        activity = (MainActivity) app.startActivitySync(
                new Intent(app.getTargetContext(), MainActivity.class)
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        app.runOnMainSync(() -> editor = activity.findViewById(android.R.id.input));
        control("Actions", true);
        control("New document", true);
        control("New blank document", true);
        control("Read", false);
        await("New document", () -> editor.isShown() && editor.length() == 0);
        app.runOnMainSync(() -> editor.getText().insert(0, "First.\n@pagebreak(A3)\nSecond."));
        control("Read", true);
        control("Outline, page 1 / 2", false);
        ContentResolver resolver = activity.getContentResolver();
        for (String format : new String[]{"SVG", "PNG"}) {
            ContentValues values = new ContentValues();
            values.put(MediaStore.MediaColumns.DISPLAY_NAME, "NotumPages-" + System.nanoTime() + ".zip");
            values.put(MediaStore.MediaColumns.MIME_TYPE, "application/zip");
            values.put(MediaStore.MediaColumns.IS_PENDING, 1);
            Uri file = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values);
            assertNotNull(file);
            try {
                control("Actions", true);
                control("Export", true);
                IntentFilter filter = new IntentFilter(Intent.ACTION_CREATE_DOCUMENT);
                filter.addCategory(Intent.CATEGORY_OPENABLE);
                filter.addDataType("application/zip");
                Instrumentation.ActivityMonitor monitor = app.addMonitor(filter,
                        new Instrumentation.ActivityResult(Activity.RESULT_OK, new Intent().setData(file)), true);
                try {
                    control("All " + format + " pages (.zip)", true);
                    await("Save image ZIP", () -> monitor.getHits() == 1);
                } finally {
                    app.removeMonitor(monitor);
                }
                try (ZipInputStream zip = new ZipInputStream(awaitArchive(resolver, file))) {
                    for (int page = 1; page <= 2; page++) {
                        assertEquals("page-" + page + "." + format.toLowerCase(java.util.Locale.ROOT),
                                zip.getNextEntry().getName());
                        assertEquals(format.equals("PNG") ? 0x89 : '<', zip.read());
                        zip.closeEntry();
                    }
                    assertTrue(zip.getNextEntry() == null);
                }
            } finally {
                resolver.delete(file, null, null);
            }
        }
    }

    // The provider may expose an incomplete write. Our archives have no ZIP
    // comment, so wait for the end-of-central-directory record at the tail.
    private ByteArrayInputStream awaitArchive(ContentResolver resolver, Uri file) throws IOException {
        long deadline = SystemClock.uptimeMillis() + 15000;
        do {
            try (InputStream input = resolver.openInputStream(file)) {
                assertNotNull(input);
                ByteArrayOutputStream buffer = new ByteArrayOutputStream();
                byte[] chunk = new byte[8192];
                for (int n; (n = input.read(chunk)) > 0;) buffer.write(chunk, 0, n);
                byte[] data = buffer.toByteArray();
                int end = data.length - 22;
                if (end > 0 && data[end] == 'P' && data[end + 1] == 'K'
                        && data[end + 2] == 5 && data[end + 3] == 6) return new ByteArrayInputStream(data);
            }
            SystemClock.sleep(100);
        } while (SystemClock.uptimeMillis() < deadline);
        throw new AssertionError("Image archive did not finish writing");
    }

    // Re-query the virtual button tree on each frame. The initial preview
    // replaces the first controls as soon as it learns the page count.
    private void control(String label, boolean click) {
        long deadline = SystemClock.uptimeMillis() + 20000;
        StringBuilder visible = new StringBuilder();
        do {
            visible.setLength(0);
            AccessibilityNodeInfo node = findButton(app.getUiAutomation().getRootInActiveWindow(), label, visible);
            if (node != null && (!click || node.performAction(AccessibilityNodeInfo.ACTION_CLICK))) return;
            SystemClock.sleep(100);
        } while (SystemClock.uptimeMillis() < deadline);
        fail("Missing " + label + ". Buttons:" + visible);
    }

    private AccessibilityNodeInfo findButton(AccessibilityNodeInfo node, String label, StringBuilder visible) {
        if (node == null) return null;
        if (activity.getPackageName().contentEquals(String.valueOf(node.getPackageName()))
                && node.isClickable() && node.isVisibleToUser()) {
            visible.append(" ").append(node.getContentDescription());
            if (label.equals(String.valueOf(node.getContentDescription()))) return node;
        }
        for (int i = 0; i < node.getChildCount(); i++) {
            AccessibilityNodeInfo match = findButton(node.getChild(i), label, visible);
            if (match != null) return match;
        }
        return null;
    }

    @Test
    public void sourcePickerPreservesFileExtensions() {
        for (String extension : new String[]{"notum", "md", "markdown"}) {
            String name = "Draft." + extension;
            Intent intent = Documents.createIntent(name, "");
            assertEquals(Intent.ACTION_CREATE_DOCUMENT, intent.getAction());
            assertEquals(name, intent.getStringExtra(Intent.EXTRA_TITLE));
            String mapped = MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension);
            assertTrue("Provider would append a different suffix to " + name,
                    "application/octet-stream".equals(intent.getType()) || intent.getType().equals(mapped));
        }
    }

    @Test
    public void splitSourceCoastsAndStopsOnTouch() {
        activity = (MainActivity) app.startActivitySync(
                new Intent(app.getTargetContext(), MainActivity.class)
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        app.runOnMainSync(() -> editor = activity.findViewById(android.R.id.input));
        key(KeyEvent.KEYCODE_2);
        await("Split manuscript", () -> editor.isShown() && editor.getHeight() > 0
                && editor.getHeight() <= editor.getRootView().getHeight() / 2 + 1
                && editor.getLayout() != null && editor.getLayout().getHeight() > 4 * editor.getHeight());
        try {
            long down = SystemClock.uptimeMillis();
            touch(down, 0, MotionEvent.ACTION_DOWN, .87f);
            for (int i = 1; i < 10; i++) {
                touch(down, 16 * i, MotionEvent.ACTION_MOVE, .87f - .072f * i);
            }
            touch(down, 160, MotionEvent.ACTION_UP, .15f);
            int atLift = scrollY();
            assertTrue("Source did not drag", atLift > 0);
            SystemClock.sleep(120);
            assertTrue("No momentum after release", scrollY() > atLift + 40);

            long brake = SystemClock.uptimeMillis();
            touch(brake, 0, MotionEvent.ACTION_DOWN, .5f);
            int stopped = scrollY();
            touch(brake, 50, MotionEvent.ACTION_UP, .5f);
            SystemClock.sleep(180);
            assertEquals("Tap should stop the fling", stopped, scrollY());
        } finally {
            app.runOnMainSync(() -> editor.scrollTo(0, 0));
            app.waitForIdleSync();
            key(KeyEvent.KEYCODE_3);
            await("Return to Read", () -> !editor.isShown());
        }
    }

    private int scrollY() {
        AtomicInteger value = new AtomicInteger();
        app.runOnMainSync(() -> value.set(editor.getScrollY()));
        return value.get();
    }

    private void touch(long down, int elapsed, int action, float y) {
        long at = down + elapsed;
        SystemClock.sleep(Math.max(0, at - SystemClock.uptimeMillis()));
        app.runOnMainSync(() -> {
            MotionEvent event = MotionEvent.obtain(down, at, action,
                    editor.getWidth() * .5f, editor.getHeight() * y, 0);
            event.setSource(InputDevice.SOURCE_TOUCHSCREEN);
            try {
                editor.dispatchTouchEvent(event);
            } finally {
                event.recycle();
            }
        });
    }

    @Test
    public void editSaveAndReopen() throws Exception {
        // Android 10+ lets the test create a private pending item without storage permissions.
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q);
        activity = (MainActivity) app.startActivitySync(
                new Intent(app.getTargetContext(), MainActivity.class)
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        app.runOnMainSync(() -> editor = activity.findViewById(android.R.id.input));
        assertNotNull(editor);

        key(KeyEvent.KEYCODE_N);
        await("New document", () -> editor.isShown() && editor.length() == 0);
        String source = "# Heading\n\n😀 Café";
        app.runOnMainSync(() -> {
            editor.getText().insert(0, source);
            editor.setSelection(source.indexOf("Café"), source.length());
        });
        await("Syntax highlighting", this::headingIsHighlighted);
        key(KeyEvent.KEYCODE_B);
        await("Bold selection", () -> text().endsWith("😀 **Café**"));
        app.runOnMainSync(() -> editor.command("undo", "", 0, 0));
        await("Undo", () -> text().equals(source));
        app.runOnMainSync(() -> editor.command("redo", "", 0, 0));
        await("Redo", () -> text().endsWith("😀 **Café**"));

        // Recreate while the editor is dirty. The new Activity must receive
        // an initial layout even when the GPUI bounds have not changed.
        Instrumentation.ActivityMonitor monitor = app.addMonitor(MainActivity.class.getName(), null, false);
        app.runOnMainSync(activity::recreate);
        activity = (MainActivity) app.waitForMonitorWithTimeout(monitor, 10000);
        app.removeMonitor(monitor);
        assertNotNull(activity);
        app.runOnMainSync(() -> editor = activity.findViewById(android.R.id.input));
        await("Recreated editor", () -> editor.isShown() && text().endsWith("😀 **Café**"));

        ContentResolver resolver = activity.getContentResolver();
        ContentValues values = new ContentValues();
        values.put(MediaStore.MediaColumns.DISPLAY_NAME, "EditorTest-" + System.nanoTime() + ".notum");
        values.put(MediaStore.MediaColumns.MIME_TYPE, "application/octet-stream");
        values.put(MediaStore.MediaColumns.IS_PENDING, 1);
        Uri file = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values);
        assertNotNull(file);
        try {
            picker(Intent.ACTION_CREATE_DOCUMENT, file, KeyEvent.KEYCODE_S);
            awaitContent(resolver, file, "# Heading\n\n😀 **Café**");
            // A provider can expose the bytes before the editor receives the
            // save acknowledgement. Wait for the state visible to the author.
            await("First save acknowledged", () -> !activity.hasUnsavedChanges());
            // Save to the remembered URI and verify truncation, then close the
            // tab so reopening cannot simply switch to the existing buffer.
            String shorter = "# Résumé\n";
            app.runOnMainSync(() -> editor.getText().replace(0, editor.length(), shorter));
            key(KeyEvent.KEYCODE_S);
            awaitContent(resolver, file, shorter);
            await("Second save acknowledged", () -> !activity.hasUnsavedChanges());
            // A stale tab cannot truncate bytes saved by another writer.
            try {
                Documents.writeChecked(resolver, file, "overwrite".getBytes(StandardCharsets.UTF_8),
                        "# Different".getBytes(StandardCharsets.UTF_8));
                fail("Stale save was allowed");
            } catch (IOException expected) {
                assertTrue(expected.getMessage().contains("File changed"));
            }
            awaitContent(resolver, file, shorter);
            key(KeyEvent.KEYCODE_W);
            await("Return to original preview", () -> !editor.isShown());
            picker(Intent.ACTION_OPEN_DOCUMENT, file, KeyEvent.KEYCODE_O);
            await("Reopen saved source", () -> editor.isShown() && text().equals(shorter));
            key(KeyEvent.KEYCODE_2);
            await("Split view", () -> editor.isShown() && editor.getHeight() > 0
                    && (editor.getWidth() <= editor.getRootView().getWidth() / 2 + 1
                    || editor.getHeight() <= editor.getRootView().getHeight() / 2 + 1));
            key(KeyEvent.KEYCODE_W);
            await("Close saved document", () -> !editor.isShown());
        } finally {
            resolver.delete(file, null, null);
        }
    }

    private String text() {
        return editor.getText().toString();
    }

    private boolean headingIsHighlighted() {
        for (CharacterStyle span : editor.getText().getSpans(2, 9, CharacterStyle.class)) {
            TextPaint paint = new TextPaint();
            span.updateDrawState(paint);
            if (span instanceof UpdateAppearance && paint.getColor() == 0xff192f60
                    && paint.isFakeBoldText()) return true;
        }
        return false;
    }

    // Only the picker UI is substituted. The request, Activity result,
    // content provider and callbacks into the active tab all run normally.
    private void picker(String action, Uri uri, int code) throws Exception {
        IntentFilter filter = new IntentFilter(action);
        filter.addCategory(Intent.CATEGORY_OPENABLE);
        filter.addDataType("*/*");
        Instrumentation.ActivityMonitor monitor = app.addMonitor(filter,
                new Instrumentation.ActivityResult(Activity.RESULT_OK, new Intent().setData(uri)), true);
        try {
            key(code);
            await(action, () -> monitor.getHits() == 1);
        } finally {
            app.removeMonitor(monitor);
        }
    }

    private void key(int code) {
        app.runOnMainSync(() -> {
            long time = SystemClock.uptimeMillis();
            assertTrue(activity.dispatchKeyEvent(new KeyEvent(time, time, KeyEvent.ACTION_DOWN,
                    code, 0, KeyEvent.META_CTRL_ON)));
            activity.dispatchKeyEvent(new KeyEvent(time, time, KeyEvent.ACTION_UP,
                    code, 0, KeyEvent.META_CTRL_ON));
        });
    }

    private void await(String step, BooleanSupplier condition) {
        long deadline = SystemClock.uptimeMillis() + 10000;
        AtomicBoolean done = new AtomicBoolean();
        do {
            app.runOnMainSync(() -> done.set(condition.getAsBoolean()));
            if (done.get()) return;
            SystemClock.sleep(60);
        } while (SystemClock.uptimeMillis() < deadline);
        throw new AssertionError(step + " timed out");
    }

    private void awaitContent(ContentResolver resolver, Uri file, String expected) throws Exception {
        long deadline = SystemClock.uptimeMillis() + 10000;
        String actual;
        do {
            SystemClock.sleep(100);
            try (InputStream input = resolver.openInputStream(file)) {
                assertNotNull(input);
                ByteArrayOutputStream bytes = new ByteArrayOutputStream();
                byte[] buffer = new byte[1024];
                for (int n; (n = input.read(buffer)) != -1;) bytes.write(buffer, 0, n);
                actual = bytes.toString(StandardCharsets.UTF_8.name());
                if (expected.equals(actual)) return;
            }
        } while (SystemClock.uptimeMillis() < deadline);
        assertEquals(expected, actual);
    }
}
