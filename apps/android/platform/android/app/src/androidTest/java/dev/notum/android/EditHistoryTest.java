package dev.notum.android;

import static org.junit.Assert.*;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.util.Arrays;

import org.junit.Test;

public class EditHistoryTest {
    private static byte[] encode(EditHistory history, String source) throws IOException {
        ByteArrayOutputStream buffer = new ByteArrayOutputStream();
        history.write(new DataOutputStream(buffer), source);
        return buffer.toByteArray();
    }

    private static EditHistory decode(byte[] bytes, String source) throws IOException {
        return EditHistory.read(new DataInputStream(new ByteArrayInputStream(bytes)), source);
    }

    @Test public void restoresUnicodeEditsSelectionScrollAndRedo() throws IOException {
        EditHistory history = new EditHistory();
        String source = "λ😀";
        history.record(1, "a", "😀", 1, 2, 50);
        history.record(3, "", "!", 3, 3, 80);
        EditHistory.Change undo = history.take(false, source + "!", 4, 4);
        assertEquals("!", undo.expected);
        history.anchor = 1;
        history.caret = 3;
        history.scrollY = 175;
        EditHistory restored = decode(encode(history, source), source);
        assertEquals(1, restored.anchor);
        assertEquals(3, restored.caret);
        assertEquals(175, restored.scrollY);
        assertTrue(restored.canApply(true));
        EditHistory.Change prior = restored.take(false, source, 1, 3);
        assertEquals(1, prior.at);
        assertEquals("😀", prior.expected);
        assertEquals("a", prior.replacement);
        assertEquals(2, prior.caret);
        assertEquals("😀", restored.take(true, "λa", 1, 2).replacement);
        assertEquals("!", restored.take(true, source, 3, 3).replacement);
    }

    @Test public void typingGroupsAndNewEditsInvalidateRedo() {
        EditHistory history = new EditHistory();
        history.record(0, "", "a", 0, 0, 10);
        history.record(1, "", "b", 1, 1, 80);
        history.record(2, "", "c", 2, 2, 950);
        assertEquals("c", history.take(false, "abc", 3, 3).expected);
        assertEquals("ab", history.take(false, "ab", 2, 2).expected);
        history.record(0, "", "d", 0, 0, 1050);
        assertFalse(history.canApply(true));
        assertNull(history.take(false, "mismatch", 0, 0));
        assertFalse(history.canApply(false));
    }

    @Test public void staleOrTruncatedHistoryIsRejected() throws IOException {
        String initial = "🙂";
        byte[] bytes = encode(new EditHistory(), initial);
        try {
            decode(bytes, "🙃");
            fail("History applied to a different revision");
        } catch (IOException expected) {}
        try {
            decode(Arrays.copyOf(bytes, bytes.length - 1), initial);
            fail("Truncated history accepted");
        } catch (IOException expected) {}
    }

    @Test public void largeEditsCannotExposeStaleUndo() {
        EditHistory history = new EditHistory();
        history.record(0, "", "ok", 0, 0, 0);
        history.record(0, "ok", new String(new char[EditHistory.MAX_UNITS]), 0, 2, 1000);
        assertFalse(history.canApply(false));
        assertFalse(history.canApply(true));
    }
}
