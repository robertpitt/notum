package dev.gpui.android;

import android.content.Context;
import android.view.MotionEvent;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;

/** Mixed-window GPUI adapter. Forward Activity resume and pause on the UI thread. */
public final class GpuiSurfaceView extends SurfaceView implements SurfaceHolder.Callback {
    private static native long attach(long previous, Surface surface, float density);
    private static native void detach(long token);
    private static native void active(boolean resumed);
    private static native void cancel(long token);
    private static native boolean touch(long token, long timeNs, int action, int index, int flags,
            int device, int id, float x, float y, int id1, float x1, float y1);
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
        if (action == MotionEvent.ACTION_DOWN) claimed = resumed && token != 0;
        if (!claimed) return false;
        int count = e.getPointerCount();
        boolean ok;
        long timeNs = e.getEventTime() * 1_000_000L;
        if (count == 1 || count == 2) {
            ok = touch(token, timeNs, action, e.getActionIndex(), e.getFlags(), e.getDeviceId(),
                    e.getPointerId(0), e.getX(), e.getY(), count == 1 ? -1 : e.getPointerId(1),
                    count == 1 ? 0 : e.getX(1), count == 1 ? 0 : e.getY(1));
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
}
