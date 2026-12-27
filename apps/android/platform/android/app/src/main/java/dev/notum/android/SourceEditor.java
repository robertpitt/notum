package dev.notum.android;

import android.app.AlertDialog;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Typeface;
import android.text.Editable;
import android.text.InputType;
import android.text.Layout;
import android.text.Spanned;
import android.text.TextPaint;
import android.text.TextWatcher;
import android.text.style.CharacterStyle;
import android.text.style.UpdateAppearance;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.VelocityTracker;
import android.view.ViewConfiguration;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.Toast;
import android.widget.OverScroller;

import java.util.Arrays;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Native input connection for the source pane. Android handles the composing
 * region, selection handles, undo history, clipboard and touch scrolling.
 * GPUI owns the surrounding chrome and positions this view in logical pixels.
 */
final class SourceEditor extends EditText {
    private static native void nativeEdit(int buffer, long revision, int start, int removed, String inserted);
    private static native void nativeCursor(int buffer, long revision, int offset);
    private static native void nativeScroll(int buffer, double line);
    private static native int[] nativeHighlight(String source);
    private static native int nativePosition(String source, int byteOffset);
    private native void nativeExpand(String source, int start, int end, String action, String arg);

    private static final ExecutorService PARSER = Executors.newSingleThreadExecutor(
            job -> new Thread(null, job, "notum-syntax", 8 * 1024 * 1024));
    // Mirrors the process-lived GPUI window across Activity recreation.
    private static String source = "";
    private static int cursor, buffer;
    private static long revision;
    private int loadedBuffer;
    private boolean loaded;
    private int[] colors;
    private int paintedFrom = -1, paintedTo = -1;
    private int[] fields;
    private int field;
    private String needle = "";
    private final OverScroller fling;
    private final ViewConfiguration gestures;
    private VelocityTracker velocity;
    private int downScroll;
    private boolean interruptedFling, scrollQueued, followingPreview;
    private final Paint gutter = new Paint(Paint.ANTI_ALIAS_FLAG);
    private int[] lineStarts = {0};
    private int gutterWidth;

    SourceEditor(MainActivity activity) {
        super(activity);
        gestures = ViewConfiguration.get(activity);
        fling = new OverScroller(activity);
        setSaveEnabled(false);
        setContentDescription("Notum source");
        setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE
                | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        setImeOptions(EditorInfo.IME_FLAG_NO_EXTRACT_UI | EditorInfo.IME_FLAG_NO_FULLSCREEN);
        setTypeface(Typeface.MONOSPACE);
        setTextColor(0xff232338);
        setBackgroundColor(0xffffffff);
        setGravity(Gravity.TOP | Gravity.START);
        gutter.setTypeface(Typeface.MONOSPACE);
        gutter.setTextAlign(Paint.Align.RIGHT);
        setLineSpacing(dp(3), 1f);
        setVerticalScrollBarEnabled(true);
        setHorizontallyScrolling(false);
        addTextChangedListener(new TextWatcher() {
            private boolean splitPair;

            public void beforeTextChanged(CharSequence s, int start, int count, int after) {
                splitPair = loaded && (splitsPair(s, start) || splitsPair(s, start + count));
            }

            public void onTextChanged(CharSequence s, int start, int before, int count) {
                if (loaded && loadedBuffer == buffer) {
                    source = null;
                    revision++;
                    String inserted = android.text.TextUtils.substring(s, start, start + count);
                    reindex(start, before, inserted);
                    if (splitPair || splitsPair(s, start) || splitsPair(s, start + count)) {
                        nativeEdit(buffer, revision, -1, 0, snapshot());
                    } else {
                        nativeEdit(buffer, revision, start, before, inserted);
                    }
                }
                if (fields == null) return;
                if (start < fields[field] || start + before > fields[field + 1]) {
                    fields = null;
                    return;
                }
                int boundary = fields[field + 1];
                for (int i = field + 2; i < fields.length; i++) {
                    if (fields[i] >= boundary) fields[i] += count - before;
                }
                fields[field + 1] += count - before;
            }

            public void afterTextChanged(Editable text) {
                if (!loaded) return;
                stopFling();
                scheduleParse();
            }
        });
    }

    private static boolean splitsPair(CharSequence value, int at) {
        return at > 0 && at < value.length()
                && Character.isSurrogatePair(value.charAt(at - 1), value.charAt(at));
    }

    // Snapshot only for debounced highlighting, commands and recreation.
    private String snapshot() {
        if (source == null) source = getText().toString();
        return source;
    }

    void saveForRecreation() {
        if (loaded && loadedBuffer == buffer) {
            snapshot();
            cursor = Math.max(0, getSelectionEnd());
        }
    }

    private int dp(float value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }

    void place(boolean visible, float top, float bottom, float width, float fontSize) {
        if (!visible) {
            if (getVisibility() == VISIBLE) {
                stopMotion();
                getContext().getSystemService(InputMethodManager.class)
                        .hideSoftInputFromWindow(getWindowToken(), 0);
                clearFocus();
                setVisibility(GONE);
            }
            return;
        }
        FrameLayout.LayoutParams params = (FrameLayout.LayoutParams) getLayoutParams();
        int w = Math.max(1, dp(width)), t = dp(top), b = dp(bottom);
        if (params.width != w || params.topMargin != t || params.bottomMargin != b) {
            params.width = w;
            params.topMargin = t;
            params.bottomMargin = b;
            params.gravity = Gravity.TOP | Gravity.LEFT;
            setLayoutParams(params);
        }
        int size = dp(fontSize);
        if (getTextSize() != size) {
            setTextSize(TypedValue.COMPLEX_UNIT_PX, size);
            updateGutter();
        }
        setVisibility(VISIBLE);
        ensureLoaded();
        if (colors == null && !parsing && !queued) scheduleParse();
    }

    void load(String value, int id) {
        buffer = id;
        revision = 0;
        loaded = false;
        removeCallbacks(reportCursor);
        stopMotion();
        fields = null;
        source = value;
        cursor = 0;
        needle = "";
        colors = null;
        if (getVisibility() == VISIBLE) ensureLoaded();
    }

    private void ensureLoaded() {
        if (loaded) return;
        loadedBuffer = buffer;
        setText(source);
        indexLines();
        setSelection(Math.min(cursor, length()));
        scrollTo(0, 0);
        loaded = true;
        scheduleParse();
    }

    private void indexLines() {
        int lines = 1;
        for (int n = source.indexOf('\n'); n >= 0; n = source.indexOf('\n', n + 1)) lines++;
        if (lines != lineStarts.length) lineStarts = new int[lines];
        for (int i = 1; i < lines; i++) lineStarts[i] = source.indexOf('\n', lineStarts[i - 1]) + 1;
        updateGutter();
    }

    private int firstLineAfter(int at) {
        int found = Arrays.binarySearch(lineStarts, at);
        return found < 0 ? ~found : found + 1;
    }

    // Line starts in (start, start + removed] disappear. Only the inserted
    // fragment needs a newline scan. A same-length inline edit moves no lines.
    private void reindex(int start, int removed, String inserted) {
        int first = firstLineAfter(start);
        int tail = firstLineAfter(start + removed);
        int added = 0;
        for (int i = inserted.indexOf('\n'); i >= 0; i = inserted.indexOf('\n', i + 1)) added++;
        int delta = inserted.length() - removed;
        int[] old = lineStarts;
        int count = old.length - (tail - first) + added;
        if (old.length != count) {
            lineStarts = Arrays.copyOf(old, count);
            System.arraycopy(old, tail, lineStarts, first + added, old.length - tail);
        }
        int next = first;
        for (int i = inserted.indexOf('\n'); i >= 0; i = inserted.indexOf('\n', i + 1)) {
            lineStarts[next++] = start + i + 1;
        }
        if (delta != 0) {
            for (int i = next; i < count; i++) lineStarts[i] += delta;
        }
        if (old.length != count) updateGutter();
    }

    private void updateGutter() {
        gutter.setTextSize(Math.min(dp(13), getTextSize() * .8f));
        int digits = Math.max(2, Integer.toString(lineStarts.length).length());
        int width = Math.round(digits * gutter.measureText("0")) + dp(14);
        if (gutterWidth == width) return;
        gutterWidth = width;
        setPadding(width + dp(9), dp(12), dp(12), dp(28));
    }

    @Override
    protected void onDraw(Canvas canvas) {
        super.onDraw(canvas);
        Layout layout = getLayout();
        if (!loaded || layout == null) return;
        int x = getScrollX() + gutterWidth;
        int y = getScrollY();
        gutter.setColor(0xfff5f5fa);
        canvas.drawRect(getScrollX(), y, x, y + getHeight(), gutter);
        int last = layout.getLineForVertical(y + getHeight());
        int cursorLine = layout.getLineForOffset(Math.max(0, getSelectionEnd()));
        for (int i = layout.getLineForVertical(y); i <= last; i++) {
            // A soft-wrapped continuation has no new source line number.
            int logical = Arrays.binarySearch(lineStarts, layout.getLineStart(i));
            if (logical < 0) continue;
            gutter.setColor(i == cursorLine ? 0xff5139bd : 0xff666880);
            canvas.drawText(Integer.toString(logical + 1), x - dp(7),
                    getTotalPaddingTop() + layout.getLineBaseline(i), gutter);
        }
    }

    private final Runnable reportCursor = () -> {
        if (loaded && loadedBuffer == buffer && getSelectionEnd() >= 0) {
            cursor = getSelectionEnd();
            nativeCursor(buffer, revision, cursor);
        }
    };

    @Override
    protected void onSelectionChanged(int start, int end) {
        super.onSelectionChanged(start, end);
        if (loaded) {
            // Android can move the selection before the TextWatcher sees the edit.
            removeCallbacks(reportCursor);
            post(reportCursor);
        }
    }

    // EditText handles touch selection, drag scrolling and the IME. Continue
    // a real drag with Android's fling curve only after the finger is lifted.
    @Override
    public boolean onTouchEvent(MotionEvent event) {
        int action = event.getActionMasked();
        if (action == MotionEvent.ACTION_DOWN) {
            interruptedFling = !fling.isFinished();
            stopFling();
            forgetVelocity();
            downScroll = getScrollY();
            velocity = VelocityTracker.obtain();
        }
        if (action == MotionEvent.ACTION_CANCEL || event.getPointerCount() > 1) {
            forgetVelocity();
            interruptedFling = false;
        }
        if (velocity != null) velocity.addMovement(event);
        if (action != MotionEvent.ACTION_UP || velocity == null) {
            return super.onTouchEvent(event);
        }

        velocity.computeCurrentVelocity(1000, gestures.getScaledMaximumFlingVelocity());
        int speed = -Math.round(velocity.getYVelocity());
        forgetVelocity();
        int distance = getScrollY() - downScroll;
        boolean dragged = Math.abs(distance) > gestures.getScaledTouchSlop();
        if (interruptedFling && !dragged) {
            // Tap to brake without moving the caret or opening the keyboard.
            MotionEvent cancel = MotionEvent.obtain(event);
            cancel.setAction(MotionEvent.ACTION_CANCEL);
            super.onTouchEvent(cancel);
            cancel.recycle();
            return true;
        }
        boolean handled = super.onTouchEvent(event);
        if (dragged && !hasSelection() && Math.abs(speed) >= gestures.getScaledMinimumFlingVelocity()
                && Integer.signum(speed) == Integer.signum(distance)) {
            fling.fling(0, getScrollY(), 0, speed, 0, 0, 0, maxScrollY());
            postInvalidateOnAnimation();
        }
        return handled;
    }

    private int maxScrollY() {
        Layout layout = getLayout();
        return layout == null ? 0 : Math.max(0, layout.getHeight()
                + getTotalPaddingTop() + getTotalPaddingBottom() - getHeight());
    }

    @Override
    public void computeScroll() {
        if (fling == null || fling.isFinished()) {
            super.computeScroll();
        } else if (fling.computeScrollOffset()) {
            scrollTo(0, Math.max(0, Math.min(maxScrollY(), fling.getCurrY())));
            if (!fling.isFinished()) postInvalidateOnAnimation();
        }
    }

    private void stopFling() {
        fling.forceFinished(true);
    }

    private void forgetVelocity() {
        if (velocity != null) {
            velocity.recycle();
            velocity = null;
        }
    }

    void stopMotion() {
        stopFling();
        forgetVelocity();
        removeCallbacks(reportScroll);
        scrollQueued = false;
    }

    @Override
    protected void onDetachedFromWindow() {
        saveForRecreation();
        removeCallbacks(reportCursor);
        removeCallbacks(parse);
        stopMotion();
        super.onDetachedFromWindow();
    }

    // Publish one fractional logical line per display frame. A wrapped line
    // may occupy many screen rows, so integer positions make the paper jump.
    private int logicalTop(Layout layout, int line) {
        return line >= lineStarts.length ? layout.getHeight()
                : layout.getLineTop(layout.getLineForOffset(lineStarts[line]));
    }

    private final Runnable reportScroll = () -> {
        scrollQueued = false;
        Layout layout = getLayout();
        if (!loaded || layout == null || getVisibility() != VISIBLE) return;
        int y = Math.max(0, getScrollY());
        int first = layout.getLineStart(layout.getLineForVertical(y));
        int index = Arrays.binarySearch(lineStarts, first);
        int line = index >= 0 ? index : Math.max(0, -index - 2);
        int start = logicalTop(layout, line);
        int height = Math.max(1, logicalTop(layout, line + 1) - start);
        nativeScroll(buffer, line + Math.min(1., Math.max(0., (y - start) / (double) height)));
    };

    @Override
    protected void onScrollChanged(int x, int y, int oldX, int oldY) {
        super.onScrollChanged(x, y, oldX, oldY);
        if (!loaded) return;
        if (!followingPreview && !scrollQueued) {
            scrollQueued = true;
            postOnAnimation(reportScroll);
        }
        schedulePaint();
    }

    private void scrollToLine(double logical) {
        Layout layout = getLayout();
        if (layout == null || !Double.isFinite(logical)) return;
        stopMotion();
        int line = Math.max(0, Math.min((int)logical, lineStarts.length - 1));
        int start = logicalTop(layout, line);
        int y = start + (int)Math.round((logical - line) * (logicalTop(layout, line + 1) - start));
        followingPreview = true;
        try {
            scrollTo(0, Math.max(0, Math.min(maxScrollY(), y)));
        } finally {
            followingPreview = false;
        }
    }

    // Highlight only the visible text and one screen above/below. Applying
    // thousands of spans at once makes Android's Editable expensive to change.
    private boolean parsing, queued;
    private final Runnable parse = () -> {
        queued = false;
        if (!loaded || getVisibility() != VISIBLE || parsing) return;
        parsing = true;
        String snapshot = snapshot();
        PARSER.execute(() -> {
            int[] runs = nativeHighlight(snapshot);
            post(() -> {
                parsing = false;
                if (source != snapshot) {
                    scheduleParse();
                    return;
                }
                colors = runs;
                paintedFrom = paintedTo = -1;
                schedulePaint();
            });
        });
    };

    private void scheduleParse() {
        colors = null;
        queued = true;
        removeCallbacks(parse);
        postDelayed(parse, 90);
    }

    // UpdateAppearance invalidates TextView's hardware display list when
    // asynchronous highlighting arrives after a line has already been drawn.
    private static final class Ink extends CharacterStyle implements UpdateAppearance {
        private final int value;

        Ink(int value) {
            this.value = value;
        }

        @Override
        public void updateDrawState(TextPaint paint) {
            paint.setColor(0xff000000 | value);
            if ((value & 0x01000000) != 0) paint.setFakeBoldText(true);
            if ((value & 0x02000000) != 0) paint.setTextSkewX(-0.2f);
        }
    }

    private final Runnable paint = () -> {
        Layout layout = getLayout();
        if (colors == null || layout == null || getHeight() <= 0 || !loaded) return;
        int y = getScrollY(), h = getHeight();
        int from = layout.getLineStart(layout.getLineForVertical(y));
        int to = layout.getLineEnd(layout.getLineForVertical(y + h));
        if (from >= paintedFrom && to <= paintedTo) return;
        paintedFrom = layout.getLineStart(layout.getLineForVertical(Math.max(0, y - h)));
        paintedTo = layout.getLineEnd(layout.getLineForVertical(y + 2 * h));
        Editable text = getText();
        // Never remove Android's composing spans, selection or suggestions.
        for (Ink existing : text.getSpans(0, text.length(), Ink.class)) text.removeSpan(existing);
        for (int i = 0; i < colors.length && colors[i] < paintedTo; i += 3) {
            if (colors[i + 1] <= paintedFrom) continue;
            text.setSpan(new Ink(colors[i + 2]), colors[i], colors[i + 1], Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        }
    };

    private void schedulePaint() {
        removeCallbacks(paint);
        postOnAnimation(paint);
    }

    @Override
    protected void onSizeChanged(int w, int h, int oldW, int oldH) {
        super.onSizeChanged(w, h, oldW, oldH);
        stopMotion();
        schedulePaint();
    }

    void command(String action, String arg, int start, int end) {
        stopFling();
        if ("filter".equals(action)) {
            prompt("Search commands", arg, false, query -> MainActivity.emit("filter", query));
            return;
        }
        ensureLoaded();
        int a = Math.max(0, Math.min(getSelectionStart(), getSelectionEnd()));
        int b = Math.max(a, Math.max(getSelectionStart(), getSelectionEnd()));
        switch (action) {
            case "snapshot":
                nativeEdit(buffer, revision, -1, 0, snapshot());
                return;
            case "focus":
                post(() -> {
                    requestFocus();
                    getContext().getSystemService(InputMethodManager.class).showSoftInput(this, 0);
                });
                return;
            case "undo": onTextContextMenuItem(android.R.id.undo); return;
            case "redo": onTextContextMenuItem(android.R.id.redo); return;
            case "copy": onTextContextMenuItem(android.R.id.copy); return;
            case "cut": onTextContextMenuItem(android.R.id.cut); return;
            case "paste": onTextContextMenuItem(android.R.id.pasteAsPlainText); return;
            case "selectAll": selectAll(); return;
            case "find": case "replace":
                search("replace".equals(action), a < b ? snapshot().substring(a, b) : needle);
                return;
            case "nextMatch": case "prevMatch":
                if (needle.isEmpty()) search(false, "");
                else find("prevMatch".equals(action));
                return;
            case "go":
                if (arg.isEmpty()) prompt("Go to line", "", true, this::goToLine);
                else goToLine(arg);
                return;
            case "at": select(nativePosition(snapshot(), number(arg))); return;
            case "scroll": scrollToLine(Double.parseDouble(arg)); return;
            case "wrap": case "snippet": nativeExpand(snapshot(), a, b, action, arg); return;
            case "nextField": nextField(); return;
            case "insert": replace(a, b, arg); return;
            case "replaceRange":
                replace(nativePosition(snapshot(), start), nativePosition(snapshot(), end), arg);
                return;
            default: editLines(action, a, b);
        }
    }

    private void replace(int a, int b, String value) {
        getText().replace(a, b, value);
        select(a + value.length());
    }

    private void select(int offset) {
        select(offset, offset);
    }

    private void select(int start, int end) {
        requestFocus();
        setSelection(start, end);
        post(() -> {
            if (loaded && getLayout() != null) bringPointIntoView(getSelectionEnd());
        });
    }

    private void applyExpansion(String replacement, int[] offsets) {
        replace(offsets[0], offsets[1], replacement);
        fields = offsets;
        field = 0;
        nextField();
    }

    private boolean nextField() {
        if (fields == null) return false;
        field += 2;
        if (field + 1 >= fields.length) {
            fields = null;
            return false;
        }
        select(fields[field], fields[field + 1]);
        return true;
    }

    @Override
    public boolean onKeyDown(int keyCode, KeyEvent event) {
        if (keyCode == KeyEvent.KEYCODE_TAB && nextField()) return true;
        String action = null;
        if (event.isCtrlPressed() || event.isMetaPressed()) {
            if (keyCode == KeyEvent.KEYCODE_SLASH) action = "toggleComment";
            if (keyCode == KeyEvent.KEYCODE_L) action = "selectLine";
            if (keyCode == KeyEvent.KEYCODE_K && event.isShiftPressed()) action = "deleteLine";
        }
        if (event.isAltPressed()) {
            if (keyCode == KeyEvent.KEYCODE_DPAD_UP) action = event.isShiftPressed() ? "duplicateUp" : "moveUp";
            if (keyCode == KeyEvent.KEYCODE_DPAD_DOWN) action = event.isShiftPressed() ? "duplicate" : "moveDown";
        }
        if (keyCode == KeyEvent.KEYCODE_F3) action = event.isShiftPressed() ? "prevMatch" : "nextMatch";
        if (action == null) return super.onKeyDown(keyCode, event);
        command(action, "", 0, 0);
        return true;
    }

    private static int number(String input) {
        try {
            return Integer.parseInt(input);
        } catch (NumberFormatException ex) {
            return 0;
        }
    }

    private void goToLine(String value) {
        select(lineStarts[Math.max(0, Math.min(lineStarts.length - 1, number(value) - 1))]);
    }

    private interface Accept {
        void accept(String value);
    }

    private EditText field(String hint, String value) {
        EditText edit = new EditText(getContext());
        edit.setSingleLine();
        edit.setHint(hint);
        edit.setText(value);
        edit.selectAll();
        return edit;
    }

    private void prompt(String title, String value, boolean numeric, Accept accept) {
        EditText input = field(title, value);
        if (numeric) input.setInputType(InputType.TYPE_CLASS_NUMBER);
        new AlertDialog.Builder(getContext()).setTitle(title).setView(input)
                .setNegativeButton("Cancel", null)
                .setPositiveButton("Go", (dialog, which) -> accept.accept(input.getText().toString()))
                .show();
    }

    private void search(boolean replace, String initial) {
        LinearLayout fields = new LinearLayout(getContext());
        fields.setOrientation(LinearLayout.VERTICAL);
        fields.setPadding(dp(20), 0, dp(20), 0);
        EditText query = field("Find in source", initial);
        EditText value = field("Replacement", "");
        fields.addView(query);
        if (replace) fields.addView(value);
        AlertDialog.Builder builder = new AlertDialog.Builder(getContext())
                .setTitle(replace ? "Find and replace" : "Find in source")
                .setView(fields).setNegativeButton("Cancel", null)
                .setPositiveButton(replace ? "Replace" : "Find", (dialog, which) -> {
                    needle = query.getText().toString();
                    if (needle.isEmpty()) return;
                    if (replace && selectedMatch()) {
                        replace(getSelectionStart(), getSelectionEnd(), value.getText().toString());
                    } else if (find(false) && replace) {
                        replace(getSelectionStart(), getSelectionEnd(), value.getText().toString());
                    }
                });
        if (replace) {
            builder.setNeutralButton("Replace all", (dialog, which) -> {
                needle = query.getText().toString();
                if (needle.isEmpty()) return;
                String changed = snapshot().replace(needle, value.getText().toString());
                if (!snapshot().equals(changed)) replace(0, length(), changed);
            });
        }
        builder.show();
    }

    private boolean selectedMatch() {
        return getSelectionEnd() - getSelectionStart() == needle.length()
                && snapshot().startsWith(needle, getSelectionStart());
    }

    private boolean find(boolean previous) {
        int at = previous ? snapshot().lastIndexOf(needle, getSelectionStart() - needle.length())
                : snapshot().indexOf(needle, getSelectionEnd());
        if (at < 0) at = previous ? snapshot().lastIndexOf(needle) : snapshot().indexOf(needle);
        if (at < 0) {
            Toast.makeText(getContext(), "No matches", Toast.LENGTH_SHORT).show();
            return false;
        }
        select(at, at + needle.length());
        return true;
    }

    private int lineEnd(int at) {
        int newline = snapshot().indexOf('\n', at);
        return newline < 0 ? snapshot().length() : newline;
    }

    private int beforeBreak(int end) {
        return end > 0 && snapshot().charAt(end - 1) == '\r' ? end - 1 : end;
    }

    // Each command mutates a single contiguous range for one native undo step.
    private void editLines(String action, int a, int b) {
        int start = snapshot().lastIndexOf('\n', a - 1) + 1;
        int end = lineEnd(a == b ? b : b - 1);
        int next = Math.min(end + 1, snapshot().length());
        int stop = end == snapshot().length() ? end : beforeBreak(end);
        String block = snapshot().substring(start, stop);
        String separator = end < snapshot().length() ? snapshot().substring(stop, next)
                : start == 0 ? "\n" : snapshot().substring(beforeBreak(start - 1), start);
        int shift;
        switch (action) {
            case "selectLine":
                select(start, next);
                return;
            case "deleteLine":
                if (next == stop && start > 0) start = beforeBreak(start - 1);
                replace(start, next, "");
                return;
            case "duplicate": case "duplicateUp":
                replace(start, start, block + separator);
                shift = "duplicateUp".equals(action) ? 0 : block.length() + separator.length();
                break;
            case "moveUp":
                if (start == 0) return;
                int previous = snapshot().lastIndexOf('\n', start - 2) + 1;
                int split = beforeBreak(start - 1);
                replace(previous, stop, block + snapshot().substring(split, start)
                        + snapshot().substring(previous, split));
                shift = previous - start;
                break;
            case "moveDown":
                if (end == snapshot().length()) return;
                int following = lineEnd(next);
                if (following < snapshot().length()) following = beforeBreak(following);
                replace(start, following, snapshot().substring(next, following) + separator + block);
                shift = following - stop;
                break;
            case "toggleComment":
                String[] lines = block.split("\n", -1);
                boolean remove = !block.trim().isEmpty();
                for (String line : lines) {
                    String code = line.trim();
                    if (!code.isEmpty() && !code.startsWith("//")) remove = false;
                }
                for (int i = 0; i < lines.length; i++) {
                    String line = lines[i];
                    if (lines.length > 1 && line.trim().isEmpty()) continue;
                    int indent = 0;
                    while (indent < line.length() && (line.charAt(indent) == ' '
                            || line.charAt(indent) == '\t')) indent++;
                    String code = line.substring(indent);
                    lines[i] = line.substring(0, indent) + (remove
                            ? code.substring(code.startsWith("// ") ? 3 : 2) : "// " + code);
                }
                String changed = String.join("\n", lines);
                replace(start, stop, changed);
                if (a != b) select(start, start + changed.length());
                return;
            default:
                return;
        }
        select(Math.max(0, Math.min(length(), a + shift)), Math.max(0, Math.min(length(), b + shift)));
    }
}
