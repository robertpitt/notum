package dev.notum.android;

import static org.junit.Assert.assertTrue;

import android.app.Instrumentation;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.graphics.Point;
import android.graphics.Rect;
import android.os.SystemClock;

import androidx.test.platform.app.InstrumentationRegistry;
import androidx.test.uiautomator.UiDevice;
import androidx.test.uiautomator.UiObject;
import androidx.test.uiautomator.UiSelector;

import org.junit.Test;
import java.util.function.Predicate;

/** Exercise the actual Android pointers, JNI and GPUI surface on a portrait phone. */
public class ReaderTest {
    private final Instrumentation app = InstrumentationRegistry.getInstrumentation();

    @Test
    public void pinchAndScrollManuscript() throws Exception {
        UiDevice device = UiDevice.getInstance(app);
        String pkg = app.getTargetContext().getPackageName();
        app.startActivitySync(new Intent(app.getTargetContext(), MainActivity.class)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        assertTrue(device.findObject(new UiSelector().description("Notum documentation")).waitForExists(15000));
        openKitchenSync(device);
        int w = device.getDisplayWidth();
        Rect page = waitForBand("initial typesetting", r -> r.height() > w / 10);
        int y = page.centerY();
        UiObject reader = device.findObject(new UiSelector().packageName(pkg));
        assertTrue(reader.performTwoPointerGesture(
                new Point(w * 3 / 8, y), new Point(w * 5 / 8, y),
                new Point(w / 4, y), new Point(w * 3 / 4, y), 40));
        Rect zoomed = waitForBand("zoom in", r -> r.height() > page.height() * 1.7);
        assertTrue("pinch drifted away from the artwork",
                Math.abs(zoomed.centerY() - y) < page.height() / 2);
        assertTrue(reader.performTwoPointerGesture(
                new Point(w / 4, y), new Point(w * 3 / 4, y),
                new Point(w * 2 / 5, y), new Point(w * 3 / 5, y), 40));
        Rect fitted = waitForBand("zoom out", r -> Math.abs(r.height() - page.height()) < 10);
        assertTrue(device.swipe(w / 2, y, w / 2, y - w / 8, 60));
        waitForBand("scroll up", r -> r.centerY() < fitted.centerY() - w / 15);
    }

    // Keep the known teal artwork as the gesture fixture regardless of the startup tab.
    static void openKitchenSync(UiDevice device) throws Exception {
        for (String label : new String[]{"Actions", "New document", "Kitchen Sync example"}) {
            UiObject button = device.findObject(new UiSelector().description(label));
            assertTrue(label, button.waitForExists(10000) && button.click());
        }
    }

    private Rect waitForBand(String step, Predicate<Rect> matches) {
        long deadline = SystemClock.uptimeMillis() + 15000;
        Rect band = new Rect();
        do {
            SystemClock.sleep(150);
            Bitmap frame = app.getUiAutomation().takeScreenshot();
            if (frame == null) continue;
            band = specimenBand(frame);
            frame.recycle();
            if (!band.isEmpty() && matches.test(band)) return band;
        } while (SystemClock.uptimeMillis() < deadline);
        throw new AssertionError(step + " failed, last specimen bounds " + band);
    }

    // Kitchen Sync's first page has a wide teal type specimen. Measure its
    // painted pixels so a stale or blank surface cannot pass on state alone.
    private static Rect specimenBand(Bitmap frame) {
        int w = frame.getWidth();
        Rect band = new Rect();
        // The next page has a second swatch. Ignore rows below the first band.
        for (int y = 0; y < frame.getHeight(); y += 4) {
            if (!band.isEmpty() && y - band.bottom > w / 20) break;
            int matches = 0;
            for (int x = 0; x < w; x += 8) {
                int c = frame.getPixel(x, y);
                if (Color.red(c) < 25 && Math.abs(Color.green(c) - 105) < 20
                        && Math.abs(Color.blue(c) - 100) < 20) {
                    matches++;
                }
            }
            if (matches * 8 > w / 10) band.union(0, y, w, y + 4);
        }
        return band;
    }
}
