package dev.notum.android;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import android.content.ClipData;
import android.content.ContentResolver;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.pm.ProviderInfo;
import android.net.Uri;
import androidx.test.platform.app.InstrumentationRegistry;

import org.junit.Test;

import java.io.IOException;
import java.nio.charset.StandardCharsets;

/** Exercise Android resolution and real app-private streams without opening a system chooser. */
public class DocumentIntegrationTest {
    private final Context context = InstrumentationRegistry.getInstrumentation().getTargetContext();

    @Test
    public void filesAndShareTargetsAcceptSourceDocumentsAndRequireAUriGrant() {
        Uri file = Uri.parse("content://test.provider/notes.md");
        for (String type : new String[]{"text/markdown", "application/octet-stream", "text/x-notum"}) {
            Intent view = new Intent(Intent.ACTION_VIEW).setPackage(context.getPackageName())
                    .setDataAndType(file, type);
            assertNotNull(view.resolveActivity(context.getPackageManager()));
            assertNull(Documents.incomingUri(view));
            view.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            assertEquals(file, Documents.incomingUri(view));

            Intent send = new Intent(Intent.ACTION_SEND).setPackage(context.getPackageName())
                    .setType(type).putExtra(Intent.EXTRA_STREAM, file)
                    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            assertNotNull(send.resolveActivity(context.getPackageManager()));
            assertNull(Documents.incomingUri(send));
            send.setClipData(ClipData.newRawUri("notes", file));
            assertEquals(file, Documents.incomingUri(send));
            send.putExtra(Intent.EXTRA_STREAM, Uri.parse("content://other.provider/private.notum"));
            assertNull(Documents.incomingUri(send));
        }
        Intent local = new Intent(Intent.ACTION_VIEW, Uri.parse("file:///data/local/tmp/file.md"))
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        assertNull(Documents.incomingUri(local));
    }

    @Test
    public void generatedExportsGrantOnlyTheSelectedFileForReading() throws IOException {
        PackageManager pm = context.getPackageManager();
        String authority = context.getPackageName() + ".exports";
        ProviderInfo provider = pm.resolveContentProvider(authority, 0);
        assertNotNull(provider);
        assertFalse(provider.exported);
        assertTrue(provider.grantUriPermissions);
        ContentResolver resolver = context.getContentResolver();
        for (String mime : new String[]{"application/pdf", "image/png", "image/svg+xml"}) {
            byte[] payload = ("unique bytes " + mime).getBytes(StandardCharsets.UTF_8);
            Intent share = SharedExports.prepare(context, "../../unsafe.pdf", mime, payload);
            assertEquals(Intent.ACTION_SEND, share.getAction());
            assertEquals(mime, share.getType());
            assertEquals(Intent.FLAG_GRANT_READ_URI_PERMISSION, share.getFlags());
            Uri file = Documents.incomingUri(share);
            assertNotNull(file);
            try {
                assertEquals(authority, file.getAuthority());
                assertFalse(share.getStringExtra(Intent.EXTRA_TITLE).contains("/"));
                assertArrayEquals(payload, Documents.sourceBytes(resolver, file));
            } finally {
                resolver.delete(file, null, null);
            }
        }
    }

    @Test
    public void individualDocumentsHaveNoFolderAndSourcesMustBeUtf8() throws IOException {
        assertEquals("", ProjectFolder.path(context, "content://test.provider/document/notes.md"));
        assertEquals("Résumé 😀", Documents.decode("Résumé 😀".getBytes(StandardCharsets.UTF_8)));
        for (byte[] bytes : new byte[][]{{'A', 0, 'B'}, {(byte) 0xc3, 0x28}}) {
            try {
                Documents.decode(bytes);
                fail("Invalid source accepted");
            } catch (IOException expected) {
                // Expected rejection before offering a writable tab.
            }
        }
        assertTrue(ProjectFolder.manuscript("Draft.Markdown"));
        assertFalse(ProjectFolder.manuscript("Draft.notum.png"));
        assertTrue(ProjectFolder.validName("Chapter 2 – examples.notum"));
        for (String name : new String[]{"", ".", "..", "../escape", "a/b", "a\\b", "a:b", "\0"}) {
            assertFalse(name, ProjectFolder.validName(name));
        }
        assertEquals(0, ProjectFolder.byteLimit("secrets.db"));
        assertEquals(16 << 20, ProjectFolder.byteLimit("fragment.notum"));
        assertEquals(1 << 20, ProjectFolder.byteLimit("plot.svg"));
        assertEquals(4 << 20, ProjectFolder.byteLimit("cites.bib"));
        assertEquals(1 << 20, ProjectFolder.byteLimit("data.csv"));
        assertEquals(12 << 20, ProjectFolder.byteLimit("plot.png"));
    }
}
