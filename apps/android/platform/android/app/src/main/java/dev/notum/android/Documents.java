package dev.notum.android;

import android.app.Activity;
import android.content.ContentResolver;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.provider.OpenableColumns;
import android.webkit.MimeTypeMap;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** Only URI grants from the system picker are used. Provider I/O may involve a network. */
final class Documents {
    private static final int OPEN = 1;
    private static final int CREATE = 2;
    private static final ExecutorService IO = Executors.newSingleThreadExecutor();

    // The GPUI app and the pending write both outlive Activity recreation.
    // No Activity references or large document snapshots go into a Bundle.
    private static Documents pending;
    private final String name;
    private final byte[] data;
    private final boolean export;

    private Documents(String name, byte[] data, boolean export) {
        this.name = name;
        this.data = data;
        this.export = export;
    }

    static void open(Activity activity) {
        // Many providers classify .notum as application/octet-stream.
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*")
                .addCategory(Intent.CATEGORY_OPENABLE)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
        launch(activity, intent, OPEN);
    }

    static void write(Activity activity, String uri, String name, String mime, byte[] data,
                      byte[] expected) {
        Documents output = new Documents(name, data, !mime.isEmpty());
        if (!uri.isEmpty()) {
            output.store(activity.getContentResolver(), Uri.parse(uri), expected);
            return;
        }

        pending = output;
        launch(activity, createIntent(name, mime), CREATE);
    }

    static Intent createIntent(String name, String mime) {
        // DocumentsUI can append an extension to match the requested MIME type.
        // Mirror the provider's extension mapping, including older Android versions
        // where Markdown has no registered type. Generic binary preserves unknown suffixes.
        if (mime.isEmpty()) {
            int dot = name.lastIndexOf('.');
            if (dot < 0) name += ".notum";
            String ext = name.substring(name.lastIndexOf('.') + 1).toLowerCase(Locale.ROOT);
            String mapped = MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext);
            mime = mapped != null && mapped.startsWith("text/") ? mapped : "application/octet-stream";
        }
        return new Intent(Intent.ACTION_CREATE_DOCUMENT).setType(mime)
                .addCategory(Intent.CATEGORY_OPENABLE)
                .putExtra(Intent.EXTRA_TITLE, name);
    }

    private static void launch(Activity activity, Intent intent, int request) {
        try {
            activity.startActivityForResult(intent, request);
        } catch (RuntimeException ex) {
            pending = null;
            MainActivity.emit("error", "Cannot open file picker. " + ex.getMessage());
        }
    }

    static void result(Activity activity, int request, int result, Intent intent) {
        if (request != OPEN && request != CREATE) return;
        Documents output = pending;
        pending = null;
        if (result != Activity.RESULT_OK || intent == null || intent.getData() == null) {
            MainActivity.emit("cancelled", "");
            return;
        }
        Uri uri = intent.getData();
        if (!"content".equals(uri.getScheme())) {
            MainActivity.emit("error", "Select a file from a document provider.");
            return;
        }
        ContentResolver resolver = activity.getContentResolver();
        if (request == OPEN) {
            IO.execute(() -> read(resolver, uri));
        } else if (output != null) {
            output.store(resolver, uri, null);
        } else {
            MainActivity.emit("error", "The pending save expired. Please save again.");
        }
    }

    private static String displayName(ContentResolver resolver, Uri uri, String fallback) {
        try (Cursor cursor = resolver.query(uri, new String[]{OpenableColumns.DISPLAY_NAME},
                null, null, null)) {
            if (cursor != null && cursor.moveToFirst() && !cursor.isNull(0)) return cursor.getString(0);
        } catch (RuntimeException ignored) {
            // Some write-only providers do not implement the metadata query.
        }
        return fallback;
    }

    private static void read(ContentResolver resolver, Uri uri) {
        try (InputStream input = resolver.openInputStream(uri)) {
            if (input == null) throw new IOException("The provider is unavailable.");
            ByteArrayOutputStream bytes = new ByteArrayOutputStream();
            byte[] buffer = new byte[16384];
            for (int count; (count = input.read(buffer)) != -1;) {
                if (bytes.size() + count > 16 * 1024 * 1024) {
                    throw new IOException("Source files must be 16 MiB or smaller.");
                }
                bytes.write(buffer, 0, count);
            }
            // Reject binary or malformed UTF-8 before offering to overwrite it.
            String source = StandardCharsets.UTF_8.newDecoder()
                    .decode(ByteBuffer.wrap(bytes.toByteArray())).toString();
            if (source.indexOf('\0') >= 0) throw new IOException("Select a UTF-8 source document.");
            MainActivity.nativeEvent("opened", uri.toString(),
                    displayName(resolver, uri, "Untitled.notum"), source, 0, 0);
        } catch (IOException | RuntimeException ex) {
            MainActivity.emit("error", "Cannot open. " + ex.getMessage());
        }
    }

    // Check the last saved revision before opening a truncating descriptor.
    // SAF has no transactional compare-and-replace, so a provider can still
    // change the file between the read and write.
    private static boolean unchanged(ContentResolver resolver, Uri uri, byte[] expected)
            throws IOException {
        try (InputStream input = resolver.openInputStream(uri)) {
            if (input == null) return false;
            byte[] block = new byte[16384];
            int at = 0;
            for (int count; (count = input.read(block)) != -1;) {
                if (at + count > expected.length) return false;
                for (int i = 0; i < count; i++) {
                    if (block[i] != expected[at++]) return false;
                }
            }
            return at == expected.length;
        }
    }

    static void writeChecked(ContentResolver resolver, Uri uri, byte[] data, byte[] expected)
            throws IOException {
        if (expected != null && !unchanged(resolver, uri, expected)) {
            throw new IOException("File changed. Use Save as.");
        }
        // Explicit truncation avoids a stale suffix when the new text is shorter.
        try (OutputStream stream = resolver.openOutputStream(uri, "wt")) {
            if (stream == null) throw new IOException("The provider is unavailable.");
            stream.write(data);
        }
    }

    private void store(ContentResolver resolver, Uri uri, byte[] expected) {
        IO.execute(() -> {
            try {
                writeChecked(resolver, uri, data, expected);
            } catch (IOException | RuntimeException ex) {
                MainActivity.emit("error", "Cannot save. " + ex.getMessage());
                return;
            }
            MainActivity.nativeEvent(export ? "exported" : "saved", uri.toString(),
                    displayName(resolver, uri, name), "", 0, 0);
        });
    }
}
