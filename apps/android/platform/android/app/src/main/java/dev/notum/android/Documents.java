package dev.notum.android;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.ClipData;
import android.content.ClipDescription;
import android.content.ContentResolver;
import android.content.Context;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import android.view.DragAndDropPermissions;
import android.view.DragEvent;
import android.view.ViewGroup;
import android.webkit.MimeTypeMap;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Locale;
import java.util.UUID;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** Provider I/O can involve a network. Serialize it off both the UI and GPUI threads. */
final class Documents {
    private static final int OPEN = 1;
    private static final int CREATE = 2;
    private static final int PROJECT = 3;
    private static final int READ = Intent.FLAG_GRANT_READ_URI_PERMISSION;
    private static final int WRITE = Intent.FLAG_GRANT_WRITE_URI_PERMISSION;
    private static final int PERSIST = Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION;
    static final int MAX_SOURCE = 16 * 1024 * 1024;
    private static final ExecutorService IO = Executors.newSingleThreadExecutor();

    // The GPUI app and the pending write both outlive Activity recreation.
    // No Activity references or large document snapshots go into a Bundle.
    private static Documents pending;
    private static boolean initialized;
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
                .addFlags(READ | WRITE | PERSIST);
        launch(activity, intent, OPEN);
    }

    static void openProject(Activity activity) {
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
                .addFlags(READ | WRITE | PERSIST | Intent.FLAG_GRANT_PREFIX_URI_PERMISSION);
        launch(activity, intent, PROJECT);
    }

    static String projectPath(Activity activity, String uri) {
        return ProjectFolder.path(activity, uri);
    }

    static void attach(Activity activity, ViewGroup content, Intent intent) {
        if (!initialized) {
            initialized = true;
            IO.execute(() -> ProjectFolder.prune(activity.getApplicationContext()));
        }
        // A drop of a file opens a tab. Leave local selections and native text
        // editing drags to EditText.
        content.setOnDragListener((view, event) -> {
            if (event.getLocalState() != null) return false;
            if (event.getAction() == DragEvent.ACTION_DRAG_STARTED) {
                ClipDescription description = event.getClipDescription();
                return description != null && (description.hasMimeType("text/*")
                        || description.hasMimeType("application/octet-stream")
                        || description.hasMimeType("application/x-notum"));
            }
            if (event.getAction() != DragEvent.ACTION_DROP) return true;
            ClipData clip = event.getClipData();
            if (clip == null || clip.getItemCount() != 1) return false;
            ClipData.Item item = clip.getItemAt(0);
            if (item.getUri() == null) return importText(item.getText(),
                    clip.getDescription().getMimeType(0));
            return dropFile(activity, event, item.getUri());
        });
        // A child EditText can consume the drop before its parent. Prevent
        // TextView from coercing a URI into arbitrary unbounded editor text.
        content.findViewById(android.R.id.input).setOnDragListener((view, event) -> {
            if (event.getAction() != DragEvent.ACTION_DROP || event.getLocalState() != null) {
                return false;
            }
            ClipData clip = event.getClipData();
            if (clip == null) return false;
            for (int i = 0; i < clip.getItemCount(); i++) {
                Uri uri = clip.getItemAt(i).getUri();
                if (uri == null) continue;
                if (clip.getItemCount() == 1) return dropFile(activity, event, uri);
                MainActivity.emit("error", "Drop one document at a time.");
                return true;
            }
            return false;
        });
        receive(activity, intent);
    }

    private static boolean dropFile(Activity activity, DragEvent event, Uri uri) {
        DragAndDropPermissions grant = activity.requestDragAndDropPermissions(event);
        if (grant == null || !"content".equals(uri.getScheme())) {
            if (grant != null) grant.release();
            MainActivity.emit("error", "Drop a readable Notum or Markdown file.");
            return true;
        }
        Context context = activity.getApplicationContext();
        IO.execute(() -> {
            try {
                read(context, uri, true, true, 0);
            } finally {
                grant.release();
            }
        });
        return true;
    }

    static void receive(Activity activity, Intent intent) {
        if (intent == null) return;
        boolean send = Intent.ACTION_SEND.equals(intent.getAction());
        if (!send && !Intent.ACTION_VIEW.equals(intent.getAction())) return;
        try {
            Uri input = incomingUri(intent);
            if (send && input == null && !intent.hasExtra(Intent.EXTRA_STREAM)
                    && importText(intent.getCharSequenceExtra(Intent.EXTRA_TEXT),
                    intent.getType())) return;
            if (input == null) {
                MainActivity.emit("error", "Share a readable Notum or Markdown document.");
                return;
            }
            Context context = activity.getApplicationContext();
            int flags = intent.getFlags();
            boolean copy = send || (flags & WRITE) == 0;
            IO.execute(() -> read(context, input, copy, true, flags));
        } catch (RuntimeException invalid) {
            MainActivity.emit("error", "Cannot read the shared document.");
        }
    }

    // Extras alone are not proof of a grant. Require the URI covered by
    // Android's grant, never follow file paths or nested intents.
    @SuppressWarnings("deprecation")
    static Uri incomingUri(Intent intent) {
        if ((intent.getFlags() & READ) == 0) return null;
        Uri uri;
        if (Intent.ACTION_SEND.equals(intent.getAction())) {
            ClipData clip = intent.getClipData();
            if (clip == null || clip.getItemCount() != 1) return null;
            uri = clip.getItemAt(0).getUri();
            Uri stream = intent.getParcelableExtra(Intent.EXTRA_STREAM);
            if (stream != null && !stream.equals(uri)) return null;
        } else if (Intent.ACTION_VIEW.equals(intent.getAction())) {
            uri = intent.getData();
        } else {
            return null;
        }
        return uri != null && "content".equals(uri.getScheme()) && uri.getAuthority() != null
                ? uri : null;
    }

    private static boolean importText(CharSequence text, String type) {
        if (text == null) return false;
        String name = "text/markdown".equals(type) || "text/x-markdown".equals(type)
                ? "Shared.md" : "Shared.notum";
        String source = text.toString();
        if (source.indexOf('\0') >= 0 || source.getBytes(StandardCharsets.UTF_8).length > MAX_SOURCE) {
            MainActivity.emit("error", "Share UTF-8 text up to 16 MiB.");
        } else {
            MainActivity.nativeEvent("opened", "", name, source);
        }
        return true;
    }

    private static void persist(ContentResolver resolver, Uri uri, int flags) {
        if ((flags & PERSIST) == 0 || (flags & READ) == 0) return;
        try {
            resolver.takePersistableUriPermission(uri, flags & (READ | WRITE));
        } catch (SecurityException | IllegalArgumentException ignored) {
            // A temporary grant still permits the current editing session.
        }
    }

    static void write(Activity activity, String uri, String name, String mime, byte[] data,
                      byte[] expected) {
        if ("share:".equals(uri)) {
            IO.execute(() -> {
                try {
                    Intent send = SharedExports.prepare(activity, name, mime, data);
                    activity.runOnUiThread(() -> {
                        try {
                            if (activity.isDestroyed() || activity.isFinishing()) {
                                MainActivity.emit("cancelled", "");
                                return;
                            }
                            activity.startActivity(Intent.createChooser(send, "Share " + name));
                            MainActivity.nativeEvent("shared", "", name, "");
                        } catch (RuntimeException ex) {
                            MainActivity.emit("error", "Cannot share. " + ex.getMessage());
                        }
                    });
                } catch (IOException | RuntimeException ex) {
                    MainActivity.emit("error", "Cannot prepare the export. " + ex.getMessage());
                }
            });
            return;
        }
        Documents output = new Documents(name, data, !mime.isEmpty());
        if (!uri.isEmpty()) {
            if (!"content".equals(Uri.parse(uri).getScheme())) {
                MainActivity.emit("error", "Cannot write this location. Use Save as.");
                return;
            }
            output.store(activity.getContentResolver(), Uri.parse(uri), expected);
            return;
        }

        if (output.export && name.endsWith(".notum-project")) {
            try {
                new AlertDialog.Builder(activity).setTitle("Review project")
                        .setMessage(ProjectFolder.summary(data))
                        .setNegativeButton("Cancel", (dialog, which) -> MainActivity.emit("cancelled", ""))
                        .setOnCancelListener(dialog -> MainActivity.emit("cancelled", ""))
                        .setPositiveButton("Save copy", (dialog, which) -> output.choose(activity, mime))
                        .show();
            } catch (org.json.JSONException | RuntimeException error) {
                MainActivity.emit("error", "Cannot display project files. " + error.getMessage());
            }
            return;
        }
        output.choose(activity, mime);
    }

    private void choose(Activity activity, String mime) {
        pending = this;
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
                .addFlags(READ | WRITE | PERSIST)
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
        if (request != OPEN && request != CREATE && request != PROJECT) return;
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
        int flags = intent.getFlags();
        if (request == PROJECT || (request == CREATE && output != null && !output.export)) {
            IO.execute(() -> persist(resolver, uri, flags));
        }
        if (request == OPEN) {
            Context context = activity.getApplicationContext();
            IO.execute(() -> read(context, uri, false, false, flags));
        } else if (request == PROJECT) {
            ProjectFolder.choose(activity, uri, IO);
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

    private static void read(Context context, Uri uri, boolean copy, boolean external, int flags) {
        try {
            ContentResolver resolver = context.getContentResolver();
            String fallback = uri.getLastPathSegment();
            if (!ProjectFolder.validName(fallback)) fallback = "";
            String name = displayName(resolver, uri, external ? fallback : "Untitled.notum");
            // Import a fresh, private draft. Never retain a write grant on an archive.
            if (ProjectFolder.validName(name)
                    && name.toLowerCase(Locale.ROOT).endsWith(".notum-project")) {
                try (ParcelFileDescriptor file = resolver.openFileDescriptor(uri, "r")) {
                    if (file == null) throw new IOException("The provider is unavailable.");
                    MainActivity.nativeImportProject(file.getFd(),
                            context.getNoBackupFilesDir().getAbsolutePath(),
                            UUID.randomUUID().toString().replace("-", ""));
                }
                return;
            }
            if (!ProjectFolder.validName(name) || (external && !ProjectFolder.manuscript(name))) {
                throw new IOException("Select a .notum, .md, .markdown or .notum-project file.");
            }
            String source = decode(sourceBytes(resolver, uri));
            if (!copy) persist(resolver, uri, flags);
            MainActivity.nativeEvent("opened", copy ? "" : uri.toString(), name, source);
        } catch (IOException | RuntimeException ex) {
            MainActivity.emit("error", "Cannot open. " + ex.getMessage());
        }
    }

    static void checkExternal(MainActivity activity, long tabId, String uri, byte[] expected) {
        ContentResolver resolver = activity.getContentResolver();
        IO.execute(() -> {
            try {
                byte[] current = sourceBytes(resolver, Uri.parse(uri));
                if (!Arrays.equals(expected, current)) {
                    MainActivity.nativeEvent("external", uri, Long.toString(tabId), decode(current));
                } else {
                    MainActivity.nativeEvent("unchanged", uri, Long.toString(tabId), "");
                }
            } catch (IOException | RuntimeException ex) {
                MainActivity.nativeEvent("unavailable", uri, Long.toString(tabId), "");
            }
        });
    }

    static byte[] sourceBytes(ContentResolver resolver, Uri uri) throws IOException {
        if (!"content".equals(uri.getScheme())) throw new IOException("Use a document provider.");
        try (InputStream input = resolver.openInputStream(uri)) {
            if (input == null) throw new IOException("The provider is unavailable.");
            ByteArrayOutputStream bytes = new ByteArrayOutputStream();
            byte[] buffer = new byte[16384];
            for (int count; (count = input.read(buffer)) != -1;) {
                if (bytes.size() + count > MAX_SOURCE) {
                    throw new IOException("Source files must be 16 MiB or smaller.");
                }
                bytes.write(buffer, 0, count);
            }
            return bytes.toByteArray();
        }
    }

    // Reject binary or malformed UTF-8 before offering to overwrite it.
    static String decode(byte[] bytes) throws IOException {
        String source = StandardCharsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(bytes)).toString();
        if (source.indexOf('\0') >= 0) throw new IOException("Select a UTF-8 source document.");
        return source;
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
                    displayName(resolver, uri, name), "");
        });
    }
}
