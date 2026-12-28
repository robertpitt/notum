package dev.notum.android;

import android.graphics.Canvas;
import android.graphics.Paint;
import android.text.Editable;
import android.text.Spanned;
import android.text.style.LineHeightSpan;
import android.text.style.ReplacementSpan;

import java.util.Arrays;
import java.util.HashMap;

/**
 * Collapse complete source lines without editing a single UTF-16 unit. The
 * IME, clipboard, Rust byte mapping, undo history and linked preview always
 * address the original Editable. The opening line remains visible.
 */
final class SourceFolds {
    private static final class Hidden extends ReplacementSpan implements LineHeightSpan {
        @Override public int getSize(Paint p, CharSequence text, int start, int end, Paint.FontMetricsInt f) {
            return 0;
        }

        @Override public void draw(Canvas c, CharSequence text, int start, int end, float x,
                                   int top, int y, int bottom, Paint p) {}

        @Override public void chooseHeight(CharSequence text, int start, int end,
                                           int spanY, int lineY, Paint.FontMetricsInt f) {
            f.top = f.ascent = f.descent = f.bottom = f.leading = 0;
        }
    }

    private final HashMap<Integer, Hidden> collapsed = new HashMap<>();
    private final HashMap<Integer, Integer> ranges = new HashMap<>();

    void reset() {
        ranges.clear();
        collapsed.clear();
    }

    // Syntax triples end with zero-based inclusive fold row pairs tagged -1.
    int[] parse(int[] triples) {
        ranges.clear();
        int end = triples.length;
        while (end >= 3 && triples[end - 1] == -1) {
            end -= 3;
            ranges.put(triples[end], triples[end + 1]);
        }
        return end == triples.length ? triples : Arrays.copyOf(triples, end);
    }

    boolean candidate(int row) {
        return ranges.containsKey(row) || collapsed.containsKey(row);
    }

    boolean folded(int row) {
        return collapsed.containsKey(row);
    }

    int enclosing(int row) {
        int closest = -1;
        for (int first : ranges.keySet()) {
            if (first <= row && row <= ranges.get(first)) closest = Math.max(first, closest);
        }
        return closest;
    }

    void unfoldAll(Editable text) {
        for (Hidden span : collapsed.values()) text.removeSpan(span);
        collapsed.clear();
    }

    void reveal(Editable text, int position) {
        if (position < 0 || collapsed.isEmpty()) return;
        collapsed.values().removeIf(span -> {
            if (text.getSpanStart(span) <= position && position < text.getSpanEnd(span)) {
                text.removeSpan(span);
                return true;
            }
            return false;
        });
    }

    void toggle(Editable text, int[] lines, int row) {
        Hidden existing = collapsed.remove(row);
        if (existing != null) {
            text.removeSpan(existing);
            return;
        }
        Integer last = ranges.get(row);
        if (last == null || last <= row || last >= lines.length) return;
        int a = lines[row + 1], b = last + 1 < lines.length ? lines[last + 1] : text.length();
        if (a >= b) return;
        // Nested ReplacementSpans would make the layout ambiguous.
        collapsed.entrySet().removeIf(entry -> {
            Hidden span = entry.getValue();
            if (text.getSpanStart(span) < b && text.getSpanEnd(span) > a) {
                text.removeSpan(span);
                return true;
            }
            return false;
        });
        Hidden span = new Hidden();
        collapsed.put(row, span);
        text.setSpan(span, a, b, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
    }

    void edited(Editable text, int[] lines, int start, int inserted) {
        ranges.clear();
        if (collapsed.isEmpty()) return;
        Hidden[] spans = collapsed.values().toArray(new Hidden[0]);
        collapsed.clear();
        for (Hidden span : spans) {
            int a = text.getSpanStart(span), b = text.getSpanEnd(span);
            int row = Arrays.binarySearch(lines, a) - 1;
            if (row < 0 || (start < b && start + inserted >= lines[row])) text.removeSpan(span);
            else collapsed.put(row, span);
        }
    }
}
