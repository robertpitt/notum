package dev.notum.android;

import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.ArrayDeque;

/** A tab's bounded UTF-16 edit log. Each stack stores the edits to apply in that direction. */
final class EditHistory {
    static final int MAX_UNITS = 512 * 1024;
    private static final int LIMIT = 128;
    private static final int FORMAT = 1;

    static final class Change {
        final int at, anchor, caret;
        final String expected, replacement;

        Change(int at, String expected, String replacement, int anchor, int caret) {
            this.at = at;
            this.expected = expected;
            this.replacement = replacement;
            this.anchor = anchor;
            this.caret = caret;
        }

        int size() {
            return expected.length() + replacement.length();
        }
    }

    private final ArrayDeque<Change> undo = new ArrayDeque<>();
    private final ArrayDeque<Change> redo = new ArrayDeque<>();
    private int units;
    private long lastTyping = -1;
    int anchor, caret, scrollY;

    EditHistory() {}

    // Immutable changes can be shared with the writer. Neither stack may be.
    EditHistory(EditHistory from) {
        undo.addAll(from.undo);
        redo.addAll(from.redo);
        units = from.units;
        anchor = from.anchor;
        caret = from.caret;
        scrollY = from.scrollY;
    }

    void clear() {
        undo.clear();
        redo.clear();
        units = 0;
        lastTyping = -1;
    }

    boolean canApply(boolean forward) {
        return !(forward ? redo : undo).isEmpty();
    }

    void record(int at, String removed, String inserted, int anchor, int caret, long now) {
        if (removed == null || removed.length() + inserted.length() > MAX_UNITS) {
            // Never replay across an unrecorded large edit or split surrogate pair.
            clear();
            return;
        }
        if (removed.equals(inserted)) return;
        while (!redo.isEmpty()) units -= redo.removeLast().size();

        Change previous = undo.peekLast();
        boolean typed = anchor == caret && caret == at && removed.isEmpty()
                && inserted.length() == 1 && !Character.isWhitespace(inserted.charAt(0));
        if (typed && lastTyping >= 0 && now - lastTyping <= 750 && previous != null
                && previous.at + previous.expected.length() == at
                && previous.expected.length() < 128) {
            undo.removeLast();
            units -= previous.size();
            inserted = previous.expected + inserted;
            at = anchor = caret = previous.at;
        }
        lastTyping = typed ? now : -1;
        Change change = new Change(at, inserted, removed, anchor, caret);
        undo.addLast(change);
        units += change.size();
        while (units > MAX_UNITS || undo.size() > LIMIT) units -= undo.removeFirst().size();
    }

    Change take(boolean forward, String source, int anchor, int caret) {
        Change change = (forward ? redo : undo).pollLast();
        if (change == null) return null;
        if (!source.startsWith(change.expected, change.at)) {
            clear();
            return null;
        }
        lastTyping = -1;
        (forward ? undo : redo).addLast(new Change(change.at, change.replacement, change.expected,
                anchor, caret));
        return change;
    }

    private static byte[] fingerprint(String source) {
        try {
            return MessageDigest.getInstance("SHA-256").digest(source.getBytes(StandardCharsets.UTF_8));
        } catch (NoSuchAlgorithmException impossible) {
            throw new AssertionError(impossible);
        }
    }

    void write(DataOutputStream out, String source) throws IOException {
        out.writeInt(FORMAT);
        out.write(fingerprint(source));
        out.writeInt(anchor);
        out.writeInt(caret);
        out.writeInt(scrollY);
        writeStack(out, undo);
        writeStack(out, redo);
    }

    private static void writeStack(DataOutputStream out, ArrayDeque<Change> changes) throws IOException {
        out.writeInt(changes.size());
        for (Change change : changes) {
            out.writeInt(change.at);
            out.writeInt(change.anchor);
            out.writeInt(change.caret);
            out.writeInt(change.expected.length());
            out.writeChars(change.expected);
            out.writeInt(change.replacement.length());
            out.writeChars(change.replacement);
        }
    }

    static EditHistory read(DataInputStream in, String source) throws IOException {
        if (in.readInt() != FORMAT) throw new IOException("Unknown edit history");
        byte[] hash = new byte[32];
        in.readFully(hash);
        if (!MessageDigest.isEqual(hash, fingerprint(source))) throw new IOException("Stale edit history");
        EditHistory result = new EditHistory();
        result.anchor = bounded(in, source.length());
        result.caret = bounded(in, source.length());
        result.scrollY = bounded(in, Integer.MAX_VALUE);
        result.readStack(in, result.undo, source.length());
        result.readStack(in, result.redo, source.length());
        return result;
    }

    private static int bounded(DataInputStream in, int max) throws IOException {
        int value = in.readInt();
        if (value < 0 || value > max) throw new IOException("Invalid edit history");
        return value;
    }

    private void readStack(DataInputStream in, ArrayDeque<Change> stack, int length) throws IOException {
        int count = bounded(in, LIMIT - undo.size());
        for (int i = 0; i < count; ++i) {
            int at = bounded(in, length + MAX_UNITS);
            int a = bounded(in, length + MAX_UNITS);
            int b = bounded(in, length + MAX_UNITS);
            stack.addLast(new Change(at, readText(in), readText(in), a, b));
        }
    }

    private String readText(DataInputStream in) throws IOException {
        int count = bounded(in, MAX_UNITS - units);
        units += count;
        char[] value = new char[count];
        for (int i = 0; i < count; i++) value[i] = in.readChar();
        return new String(value);
    }
}
