package dev.notum.android;

import static org.junit.Assert.assertTrue;
import static org.junit.Assume.assumeTrue;

import android.app.Instrumentation;
import android.content.Intent;
import android.os.Bundle;
import android.os.SystemClock;
import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;

import androidx.test.platform.app.InstrumentationRegistry;
import androidx.test.uiautomator.UiDevice;
import androidx.test.uiautomator.UiSelector;
import java.util.Arrays;
import org.junit.Test;

/** Opt in with -e bridgeBenchmark true. Time only the synchronous UI work. */
public class BridgeBenchmark {
    private final Instrumentation app = InstrumentationRegistry.getInstrumentation();
    private MainActivity activity;
    private View surface;
    private SourceEditor editor;

    @Test
    public void measure() throws Exception {
        assumeTrue("true".equals(InstrumentationRegistry.getArguments().getString("bridgeBenchmark")));
        activity = (MainActivity) app.startActivitySync(new Intent(app.getTargetContext(), MainActivity.class)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        app.runOnMainSync(() -> {
            editor = activity.findViewById(android.R.id.input);
            surface = ((ViewGroup) editor.getParent()).getChildAt(0);
        });
        // Older revisions already open Kitchen Sync on a clean launch.
        UiDevice device = UiDevice.getInstance(app);
        if (device.findObject(new UiSelector().description("Notum documentation")).waitForExists(5000)) {
            ReaderTest.openKitchenSync(device);
        }
        SystemClock.sleep(2500);
        boolean reverse = "true".equals(InstrumentationRegistry.getArguments().getString("reverse"));
        motion(reverse ? 2 : 1);
        motion(reverse ? 1 : 2);
        app.runOnMainSync(() -> {
            long t = SystemClock.uptimeMillis();
            for (int action : new int[]{KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP}) {
                assertTrue(activity.dispatchKeyEvent(new KeyEvent(t, t, action,
                        KeyEvent.KEYCODE_1, 0, KeyEvent.META_CTRL_ON)));
            }
        });
        SystemClock.sleep(1200);
        int[] length = new int[1];
        app.runOnMainSync(() -> {
            assertTrue(editor.isShown());
            assertTrue(editor.getText().toString().startsWith("// Kitchen Sync"));
            length[0] = editor.length();
        });
        int end = length[0];
        assertTrue(end > 100);
        // Invoke the actual posted callback on both versions. Resolve it
        // once outside the timer to exclude reflection and looper delay.
        java.lang.reflect.Field field = SourceEditor.class.getDeclaredField("reportCursor");
        field.setAccessible(true);
        Runnable reportCursor = (Runnable) field.get(editor);
        app.runOnMainSync(() -> editor.setSelection(end));
        long[] cursor = new long[120];
        for (int i = -30; i < cursor.length; i++) {
            int step = i;
            app.runOnMainSync(() -> {
                long t = System.nanoTime();
                reportCursor.run();
                long elapsed = System.nanoTime() - t;
                if (step >= 0) cursor[step] = elapsed;
            });
            SystemClock.sleep(8);
        }
        report("Cursor-" + end, cursor);
        long[] times = new long[120];
        for (int i = -30; i < times.length; i++) {
            int step = i;
            app.runOnMainSync(() -> {
                String value = (step & 1) == 0 ? "x" : "y";
                long t = System.nanoTime();
                editor.getText().replace(end - 1, end, value);
                long elapsed = System.nanoTime() - t;
                if (step >= 0) times[step] = elapsed;
            });
            SystemClock.sleep(8);
        }
        report("Edit-" + end, times);
    }

    private void motion(int count) {
        long[] times = new long[400];
        long down = SystemClock.uptimeMillis();
        for (int i = -102; i <= times.length; i++) {
            int step = i;
            app.runOnMainSync(() -> {
                int n = step == -102 ? 1 : count;
                int action = step == -102 ? MotionEvent.ACTION_DOWN
                        : step == -101 && n == 2 ? MotionEvent.ACTION_POINTER_DOWN | 256
                        : step == times.length ? MotionEvent.ACTION_CANCEL : MotionEvent.ACTION_MOVE;
                MotionEvent.PointerProperties[] ids = new MotionEvent.PointerProperties[n];
                MotionEvent.PointerCoords[] coords = new MotionEvent.PointerCoords[n];
                for (int j = 0; j < n; j++) {
                    ids[j] = new MotionEvent.PointerProperties();
                    ids[j].id = 5 + j;
                    ids[j].toolType = MotionEvent.TOOL_TYPE_FINGER;
                    coords[j] = new MotionEvent.PointerCoords();
                    coords[j].x = surface.getWidth() * (.4f + .2f * j);
                    coords[j].y = surface.getHeight() * .5f + (step & 7);
                }
                MotionEvent e = MotionEvent.obtain(down, SystemClock.uptimeMillis(), action, n,
                        ids, coords, 0, 0, 1, 1, 0, 0, InputDevice.SOURCE_TOUCHSCREEN, 0);
                long t = System.nanoTime();
                boolean accepted = surface.onTouchEvent(e);
                long elapsed = System.nanoTime() - t;
                e.recycle();
                assertTrue(accepted);
                if (step >= 0 && step < times.length) times[step] = elapsed;
            });
            SystemClock.sleep(5);
        }
        report("Move-" + count, times);
    }

    private void report(String name, long[] times) {
        Arrays.sort(times);
        Bundle data = new Bundle();
        data.putString("stream", "\n" + name + " n=" + times.length
                + " median_ns=" + times[times.length / 2] + " p95_ns=" + times[times.length * 95 / 100] + "\n");
        app.sendStatus(0, data);
    }
}
