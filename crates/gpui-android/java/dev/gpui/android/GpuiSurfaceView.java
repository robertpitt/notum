package dev.gpui.android;

import android.content.Context;
import android.os.Build;
import android.view.Display;
import android.view.InputDevice;
import android.view.MotionEvent;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.Window;
import android.view.WindowManager;

/** Mixed-window GPUI adapter. Forward Activity resume and pause on the UI thread. */
public final class GpuiSurfaceView extends SurfaceView implements SurfaceHolder.Callback {
    private static native long attach(long previous, Surface surface, float density);
    private static native void detach(long token);
    private static native void active(boolean resumed);
    private static native void cancel(long token);
    private static native boolean touch(long token, long timeNs, int action, int index, int flags,
            int device, int id, float x, float y, int id1, float x1, float y1, float pressure);
    private static native boolean pointer(long token, long timeNs, int action, int device,
            int meta, float x, float y, float horizontal, float vertical);
    private static native boolean touchMany(long token, long timeNs, int action, int index, int flags,
            int device, int count, int[] ids, float[] xs, float[] ys);

    private long token;
    private boolean resumed;
    private boolean claimed;
    private final int[] ids = new int[32];
    private final float[] xs = new float[32];
    private final float[] ys = new float[32];

    public GpuiSurfaceView(Context context) {
        super(context);
        getHolder().addCallback(this);
    }

    /**
     * Opt the native controls in a mixed window into the same refresh rate
     * requested by the GPUI backend. Leave display resolution, battery policy
     * and final scheduling to Android. No polling or synthetic frames.
     */
    @SuppressWarnings("deprecation")
    public static void preferHighRefresh(Window window) {
        WindowManager.LayoutParams params = window.getAttributes();
        if (params.preferredDisplayModeId != 0 || params.preferredRefreshRate > 0) return;
        Display display = window.getWindowManager().getDefaultDisplay();
        Display.Mode active = display.getMode();
        float hz = active.getRefreshRate();
        for (Display.Mode mode : display.getSupportedModes()) {
            if (active.getPhysicalWidth() == mode.getPhysicalWidth()
                    && active.getPhysicalHeight() == mode.getPhysicalHeight()) {
                hz = Math.max(hz, mode.getRefreshRate());
            }
        }
        if (hz > 60.5f) {
            params.preferredRefreshRate = hz;
            window.setAttributes(params);
        }
    }

    public void setResumed(boolean value) {
        if (resumed == value) return;
        resumed = value;
        claimed = false;
        active(value);
    }

    @Override public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (!focused) {
            claimed = false;
            cancel(token);
        }
    }

    @Override public void surfaceCreated(SurfaceHolder holder) {
        // surfaceChanged follows creation and supplies the initial size.
    }

    @Override public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
        claimed = false;
        token = attach(token, holder.getSurface(), getResources().getDisplayMetrics().density);
    }

    @Override public void surfaceDestroyed(SurfaceHolder holder) {
        claimed = false;
        detach(token);
        token = 0;
    }

    @Override public boolean onTouchEvent(MotionEvent e) {
        int action = e.getActionMasked();
        if (action == MotionEvent.ACTION_DOWN) {
            claimed = resumed && token != 0;
            // Right and middle buttons must never activate ordinary controls.
            if (e.isFromSource(InputDevice.SOURCE_MOUSE) && e.getButtonState() != 0
                    && !e.isButtonPressed(MotionEvent.BUTTON_PRIMARY)) claimed = false;
            // Avoid waiting for a UI-frame batch before the GPUI looper can
            // see a drag. Android ends this request with the gesture.
            if (claimed) requestUnbufferedDispatch(e);
        }
        if (!claimed) return false;
        int count = e.getPointerCount();
        boolean ok;
        long timeNs = eventTimeNs(e);
        if (count == 1 || count == 2) {
            int tool = e.getToolType(0);
            float pressure = tool == MotionEvent.TOOL_TYPE_STYLUS || tool == MotionEvent.TOOL_TYPE_ERASER
                    ? e.getPressure() : -1f;
            ok = touch(token, timeNs, action, e.getActionIndex(), e.getFlags(), e.getDeviceId(),
                    e.getPointerId(0), e.getX(), e.getY(), count == 1 ? -1 : e.getPointerId(1),
                    count == 1 ? 0 : e.getX(1), count == 1 ? 0 : e.getY(1), pressure);
        } else if (count > 2 && count <= ids.length) {
            for (int i = 0; i < count; i++) {
                ids[i] = e.getPointerId(i);
                xs[i] = e.getX(i);
                ys[i] = e.getY(i);
            }
            ok = touchMany(token, timeNs, action, e.getActionIndex(), e.getFlags(), e.getDeviceId(),
                    count, ids, xs, ys);
        } else {
            cancel(token);
            ok = false;
        }
        if (!ok || action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) claimed = false;
        return ok;
    }

    private static long eventTimeNs(MotionEvent e) {
        return Build.VERSION.SDK_INT >= 34 ? e.getEventTimeNanos() : e.getEventTime() * 1_000_000L;
    }

    @Override public boolean onGenericMotionEvent(MotionEvent e) {
        if (resumed && token != 0 && e.getActionMasked() == MotionEvent.ACTION_SCROLL
                && e.isFromSource(InputDevice.SOURCE_CLASS_POINTER)) {
            return pointer(token, eventTimeNs(e), e.getActionMasked(), e.getDeviceId(),
                    e.getMetaState(), e.getX(), e.getY(), e.getAxisValue(MotionEvent.AXIS_HSCROLL),
                    e.getAxisValue(MotionEvent.AXIS_VSCROLL));
        }
        return super.onGenericMotionEvent(e);
    }

    @Override public boolean onHoverEvent(MotionEvent e) {
        // Keep accessibility touch exploration with the Android delegate.
        int tool = e.getToolType(0);
        if (resumed && token != 0 && (tool == MotionEvent.TOOL_TYPE_MOUSE
                || tool == MotionEvent.TOOL_TYPE_STYLUS || tool == MotionEvent.TOOL_TYPE_ERASER)) {
            return pointer(token, eventTimeNs(e), e.getActionMasked(), e.getDeviceId(),
                    e.getMetaState(), e.getX(), e.getY(), 0, 0);
        }
        return super.onHoverEvent(e);
    }
}
