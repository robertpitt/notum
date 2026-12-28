package dev.notum.android;

import static org.junit.Assert.*;

import android.app.Instrumentation;
import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import android.os.SystemClock;
import android.os.ParcelFileDescriptor;
import androidx.core.content.FileProvider;
import androidx.test.platform.app.InstrumentationRegistry;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

import java.io.File;
import java.math.BigInteger;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.security.MessageDigest;
import java.util.Locale;

/** Exercise the real provider stream and JNI decoder with independent v1 bytes. */
public class ProjectTransferTest {
    private final Instrumentation app = InstrumentationRegistry.getInstrumentation();
    private final Context context = app.getTargetContext();

    private static JSONObject entry(String path, byte[] data) throws Exception {
        byte[] digest = MessageDigest.getInstance("SHA-256").digest(data);
        return new JSONObject().put("path", path).put("size", data.length)
                .put("sha256", String.format(Locale.ROOT, "%064x", new BigInteger(1, digest)));
    }

    private static byte[] archive(String source, String chapter) throws Exception {
        byte[] root = source.getBytes(StandardCharsets.UTF_8);
        byte[] companion = chapter.getBytes(StandardCharsets.UTF_8);
        JSONArray files = new JSONArray().put(entry("main.notum", root))
                .put(entry("parts/chapter.notum", companion));
        byte[] header = new JSONObject().put("version", 1).put("root", "main.notum")
                .put("files", files).toString().getBytes(StandardCharsets.UTF_8);
        return ByteBuffer.allocate(4 + header.length + root.length + companion.length)
                .order(ByteOrder.LITTLE_ENDIAN).putInt(header.length).put(header)
                .put(root).put(companion).array();
    }

    private JSONObject checkpoint(String source) throws Exception {
        File file = new File(context.getNoBackupFilesDir(), "workspace.json");
        long timeout = SystemClock.uptimeMillis() + 15000;
        while (SystemClock.uptimeMillis() < timeout) {
            SystemClock.sleep(80);
            if (!file.isFile()) continue;
            JSONObject docs = new JSONObject(new String(Files.readAllBytes(file.toPath()),
                    StandardCharsets.UTF_8)).getJSONObject("workspace");
            JSONObject active = docs.getJSONArray("tabs").getJSONObject(docs.getInt("active"));
            if (source.equals(active.getString("source"))) return active;
        }
        throw new AssertionError("No checkpoint for the imported project");
    }

    @Test
    public void folderLimitsMatchPortableFontsAndSettings() {
        String family = "fonts/project-proof/";
        for (String name : new String[]{"regular.otf", "bold.otf", "italic.otf", "math.otf"}) {
            assertEquals(8 << 20, ProjectFolder.byteLimit(family, name, "main.notum"));
        }
        assertEquals(64 << 10, ProjectFolder.byteLimit(family, "LICENSE.txt", "main.notum"));
        assertEquals(4096, ProjectFolder.byteLimit(family, "permit.json", "main.notum"));
        assertEquals(0, ProjectFolder.byteLimit("fonts/wrong/", "regular.otf", "main.notum"));
        assertEquals(0, ProjectFolder.byteLimit(family, "unrelated.json", "main.notum"));
        assertEquals(16 << 10, ProjectFolder.byteLimit("", "main.notum.settings.json", "main.notum"));
        assertEquals(0, ProjectFolder.byteLimit("", "other.notum.settings.json", "main.notum"));
    }

    @Test
    public void reviewListsOnlyTheManifestFiles() throws Exception {
        String summary = ProjectFolder.summary(archive("Secret source text", "Δ chapter"));
        assertTrue(summary.contains("main.notum"));
        assertTrue(summary.contains("parts/chapter.notum"));
        assertTrue(summary.contains("SHA-256"));
        assertFalse(summary.contains("Secret source text"));
    }

    @Test
    public void reviewListsSpecialistRequests() throws Exception {
        JSONObject input = new JSONObject()
                .put("formats", new JSONArray().put("latex-zip").put("press-proof"))
                .put("template", "thesis").put("split", true).put("condition", "Coated")
                .put("title", "Print study").put("bleed_mm", 3)
                .put("rgb_sha256", "rgb-digest").put("printer_sha256", "print-digest");
        String review = Publication.describe(input);
        for (String expected : new String[]{"latex-zip", "press-proof", "thesis", "Split", "Coated",
                "Print study", "3.0 mm", "rgb-digest", "print-digest"}) {
            assertTrue(expected, review.contains(expected));
        }
    }

    private static String compare(long id, File base, File local, File incoming) throws Exception {
        int mode = ParcelFileDescriptor.MODE_READ_ONLY;
        try (ParcelFileDescriptor a = ParcelFileDescriptor.open(base, mode);
             ParcelFileDescriptor b = ParcelFileDescriptor.open(local, mode);
             ParcelFileDescriptor c = ParcelFileDescriptor.open(incoming, mode)) {
            return MergeDialog.compare(id, a.getFd(), b.getFd(), c.getFd());
        }
    }

    @Test
    public void immutableComparisonCombinesOnlyApprovedFiles() throws Exception {
        System.loadLibrary("notum_android");
        File root = Files.createTempDirectory(context.getCacheDir().toPath(), "review").toFile();
        File base = new File(root, "base"), left = new File(root, "left"), right = new File(root, "right");
        String include = "@include(\"parts/chapter.notum\")\n\n";
        try {
            Files.write(base.toPath(), archive(include + "Original", "Chapter"));
            Files.write(left.toPath(), archive(include + "Local revision", "Chapter"));
            Files.write(right.toPath(), archive(include + "Incoming revision", "Chapter"));
            assertTrue(compare(81, base, left, right).startsWith("1Conflict"));
            try {
                MergeDialog.resolve(81, 1);
                fail("Implicit conflict choice");
            } catch (RuntimeException expected) {
                assertTrue(expected.getMessage().contains("unresolved"));
            }
            compare(82, base, left, right);
            Files.write(right.toPath(), archive(include + "Original", "Revised chapter"));
            String incoming = new String(MergeDialog.resolve(82, 3), StandardCharsets.UTF_8);
            assertTrue(incoming.contains("Incoming revision"));
            assertFalse(incoming.contains("Revised chapter"));
            assertTrue(compare(83, base, left, right).startsWith("0"));
            String combined = new String(MergeDialog.resolve(83, 1), StandardCharsets.UTF_8);
            assertTrue(combined.contains("Local revision"));
            assertTrue(combined.contains("Revised chapter"));
            compare(84, base, left, right);
            assertNull(MergeDialog.resolve(84, 0));
            try {
                MergeDialog.resolve(84, 2);
                fail("A cancelled review was reused");
            } catch (RuntimeException expected) {
                assertTrue(expected.getMessage().contains("expired"));
            }
        } finally {
            Files.deleteIfExists(base.toPath());
            Files.deleteIfExists(left.toPath());
            Files.deleteIfExists(right.toPath());
            Files.deleteIfExists(root.toPath());
        }
    }

    @Test
    public void openedTransferCreatesPrivateEditableDraft() throws Exception {
        MainActivity activity = (MainActivity) app.startActivitySync(
                new Intent(context, MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        String source = "@include(\"parts/chapter.notum\")\n\nTransfer " + System.nanoTime();
        String chapter = "Δ chapter";
        byte[] bytes = archive(source, chapter);
        File cache = new File(context.getCacheDir(), "notum-exports");
        assertTrue(cache.isDirectory() || cache.mkdir());
        File archive = File.createTempFile("test-", ".notum-project", cache);
        try {
            Files.write(archive.toPath(), bytes);
            Uri uri = FileProvider.getUriForFile(context, context.getPackageName() + ".exports", archive);
            Intent intent = new Intent(Intent.ACTION_VIEW).setDataAndType(uri, "application/octet-stream")
                    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
            app.runOnMainSync(() -> activity.onNewIntent(intent));
            JSONObject doc = checkpoint(source);
            assertTrue(doc.isNull("uri"));
            assertEquals("", doc.getString("saved"));
            assertEquals("main.notum", doc.getString("name"));
            String key = doc.getString("transfer");
            assertTrue(key.matches("notum-project:[a-f0-9]{32}"));
            File snapshot = new File(context.getNoBackupFilesDir(), "transfers/" + key.substring("notum-project:".length()));
            assertEquals(chapter, new String(Files.readAllBytes(
                    new File(snapshot, "parts/chapter.notum").toPath()), StandardCharsets.UTF_8));
            app.runOnMainSync(() -> {
                SourceEditor editor = activity.findViewById(android.R.id.input);
                assertEquals(source, editor.getText().toString());
                editor.getText().append(" edited");
            });
            assertEquals(key, checkpoint(source + " edited").getString("transfer"));
            // This copy predates the current root edit. Neither an invalid
            // chapter nor a colliding key may consume the existing revision.
            String storage = context.getNoBackupFilesDir().getAbsolutePath();
            String fresh = java.util.UUID.randomUUID().toString().replace("-", "");
            String member = "parts/chapter.notum";
            try {
                MemberDialog.fork(bytes, member, "Overwritten", storage, snapshot.getName());
                fail("Reused an existing draft key");
            } catch (RuntimeException expected) {
                assertEquals(chapter, new String(Files.readAllBytes(
                        new File(snapshot, member).toPath()), StandardCharsets.UTF_8));
            }
            try {
                MemberDialog.fork(bytes, member, "@include(\"missing.notum\")", storage, fresh);
                fail("Saved a broken project");
            } catch (RuntimeException expected) {
                assertFalse(new File(storage, "transfers/" + fresh).exists());
            }
            MemberDialog.fork(bytes, member, "Revised chapter", storage, fresh);
            assertEquals("notum-project:" + fresh, checkpoint(source).getString("transfer"));
            File revised = new File(storage, "transfers/" + fresh + "/" + member);
            assertEquals("Revised chapter", new String(Files.readAllBytes(revised.toPath()), StandardCharsets.UTF_8));
            File state = new File(storage, "workspace.json");
            JSONArray tabs = new JSONObject(new String(Files.readAllBytes(state.toPath()), StandardCharsets.UTF_8))
                    .getJSONObject("workspace").getJSONArray("tabs");
            boolean retained = false;
            for (int i = 0; i < tabs.length(); ++i) {
                JSONObject tab = tabs.getJSONObject(i);
                if (key.equals(tab.optString("transfer"))) retained = (source + " edited").equals(tab.getString("source"));
            }
            assertTrue("Lost the newer root edit", retained);
            assertArrayEquals(bytes, Files.readAllBytes(archive.toPath()));
        } finally {
            archive.delete();
        }
    }
}
