package dev.notum.android;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import android.app.Instrumentation;
import android.content.Intent;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.pdf.PdfDocument;
import android.os.SystemClock;
import android.view.InputDevice;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;

import androidx.test.platform.app.InstrumentationRegistry;
import dev.gpui.android.GpuiSurfaceView;
import java.io.ByteArrayOutputStream;
import org.junit.Test;

/** Exercise the actual Android JNI entry points and PdfRenderer crop matrix. */
public class PointerAndZoomTest {
    private final Instrumentation app = InstrumentationRegistry.getInstrumentation();

    @Test
    public void mouseAndPenReachTheMixedWindow() {
        MainActivity activity = (MainActivity) app.startActivitySync(
                new Intent(app.getTargetContext(), MainActivity.class)
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        app.waitForIdleSync();
        app.runOnMainSync(() -> {
            View editor = activity.findViewById(android.R.id.input);
            GpuiSurfaceView surface = (GpuiSurfaceView) ((ViewGroup) editor.getParent()).getChildAt(0);
            assertTrue(surface.getHolder().getSurface().isValid());
            assertTrue(send(surface, MotionEvent.ACTION_HOVER_ENTER, false, 0));
            assertTrue(send(surface, MotionEvent.ACTION_HOVER_MOVE, false, 0));
            assertTrue(send(surface, MotionEvent.ACTION_HOVER_EXIT, false, 0));
            assertFalse(send(surface, MotionEvent.ACTION_DOWN, false, MotionEvent.BUTTON_SECONDARY));
            assertTrue(send(surface, MotionEvent.ACTION_DOWN, true, 0));
            assertTrue(send(surface, MotionEvent.ACTION_MOVE, true, 0));
            assertTrue(send(surface, MotionEvent.ACTION_CANCEL, true, 0));
            assertFalse(send(surface, MotionEvent.ACTION_UP, true, 0));
            assertTrue(send(surface, MotionEvent.ACTION_SCROLL, false, 0));
        });
    }

    private static boolean send(GpuiSurfaceView surface, int action, boolean pen, int buttons) {
        MotionEvent.PointerProperties pointer = new MotionEvent.PointerProperties();
        pointer.id = 0;
        pointer.toolType = pen ? MotionEvent.TOOL_TYPE_STYLUS : MotionEvent.TOOL_TYPE_MOUSE;
        MotionEvent.PointerCoords point = new MotionEvent.PointerCoords();
        point.x = surface.getWidth() / 2f;
        point.y = surface.getHeight() / 2f;
        point.pressure = pen ? .55f : 0f;
        point.setAxisValue(MotionEvent.AXIS_VSCROLL, 1f);
        long now = SystemClock.uptimeMillis();
        MotionEvent event = MotionEvent.obtain(now, now, action, 1,
                new MotionEvent.PointerProperties[]{pointer}, new MotionEvent.PointerCoords[]{point},
                0, buttons, 1, 1, 0, 0, pen ? InputDevice.SOURCE_STYLUS : InputDevice.SOURCE_MOUSE, 0);
        try {
            if (action == MotionEvent.ACTION_SCROLL) return surface.onGenericMotionEvent(event);
            if (action == MotionEvent.ACTION_HOVER_ENTER || action == MotionEvent.ACTION_HOVER_MOVE
                    || action == MotionEvent.ACTION_HOVER_EXIT) return surface.onHoverEvent(event);
            return surface.onTouchEvent(event);
        } finally {
            event.recycle();
        }
    }

    @Test
    public void zoomedPdfCropUsesFullPageCoordinates() throws Exception {
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        PdfDocument pdf = new PdfDocument();
        try {
            PdfDocument.Page page = pdf.startPage(new PdfDocument.PageInfo.Builder(100, 100, 1).create());
            Paint paint = new Paint();
            paint.setColor(Color.RED);
            page.getCanvas().drawRect(40, 50, 55, 65, paint);
            pdf.finishPage(page);
            pdf.writeTo(bytes);
        } finally {
            pdf.close();
        }
        try (PdfPreview preview = new PdfPreview(app.getTargetContext().getCacheDir(), bytes.toByteArray())) {
            byte[] tile = preview.page(0, 80, 80, 5000, 5000, 1980, 2480);
            assertEquals(80 * 80 * 4, tile.length);
            int center = (80 * 40 + 40) * 4;
            assertEquals(255, tile[center] & 255);
            assertEquals(0, tile[center + 1] & 255);
            assertEquals(0, tile[center + 2] & 255);
            assertEquals(255, tile[1] & 255);
        }
    }
}
