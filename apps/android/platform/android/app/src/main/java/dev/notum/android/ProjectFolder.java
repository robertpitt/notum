package dev.notum.android;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.ContentResolver;
import android.content.Context;
import android.content.SharedPreferences;
import android.database.Cursor;
import android.net.Uri;
import android.provider.DocumentsContract;
import android.provider.DocumentsContract.Document;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.Executor;

/**
 * Mirror a user-selected document tree into a bounded private snapshot. The Rust
 * compiler still resolves and validates every include or asset via notum-assets.
 * No content URI or provider document ID is ever used as a filesystem path.
 */
final class ProjectFolder {
    private static final String CACHE = "notum-projects";
    private static final int MIB = 1024 * 1024;
    private static final int MAX_ENTRIES = 512;
    private static final int MAX_DEPTH = 16;
    private final ContentResolver resolver;
    private final Uri tree;
    private final Set<String> visited = new HashSet<>();
    private int remaining = 64 * MIB;

    private ProjectFolder(ContentResolver resolver, Uri tree) {
        this.resolver = resolver;
        this.tree = tree;
    }

    static boolean manuscript(String name) {
        String lower = name.toLowerCase(Locale.ROOT);
        return lower.endsWith(".notum") || lower.endsWith(".md") || lower.endsWith(".markdown");
    }

    // Display the directory of an outgoing Rust-generated package only.
    // The native importer independently validates every incoming archive.
    static JSONObject manifest(byte[] bytes) throws JSONException {
        if (bytes.length < 4) throw new JSONException("Missing package directory");
        int length = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN).getInt();
        if (length <= 0 || length > bytes.length - 4 || length > 256 * 1024) {
            throw new JSONException("Invalid package directory");
        }
        return new JSONObject(new String(bytes, 4, length, StandardCharsets.UTF_8));
    }

    static String summary(byte[] bytes) throws JSONException {
        JSONObject manifest = manifest(bytes);
        JSONArray files = manifest.getJSONArray("files");
        StringBuilder text = new StringBuilder("Manuscript · ").append(manifest.getString("root"))
                .append("\nOther files and edit history stay here. Share only files you can distribute.");
        for (int i = 0; i < files.length(); ++i) {
            JSONObject entry = files.getJSONObject(i);
            text.append("\n\n").append(entry.getString("path")).append(" · ")
                    .append(entry.getInt("size")).append(" bytes\nSHA-256 ")
                    .append(entry.getString("sha256"));
        }
        if (manifest.has("fonts")) text.append("\n\nBundled fonts\n").append(manifest.getString("fonts"));
        return text.toString();
    }

    static boolean validName(String name) {
        return name != null && !name.isEmpty() && name.getBytes(StandardCharsets.UTF_8).length <= 255
                && !name.equals(".") && !name.equals("..")
                && name.indexOf('/') < 0 && name.indexOf('\\') < 0
                && name.indexOf(':') < 0 && name.chars().noneMatch(Character::isISOControl);
    }

    static int byteLimit(String name) {
        if (name.endsWith(".notum")) return Documents.MAX_SOURCE;
        if (name.endsWith(".bib")) return 4 * MIB;
        if (name.endsWith(".svg") || name.endsWith(".csv")) return MIB;
        if (name.endsWith(".png") || name.indexOf('.') < 0) return 12 * MIB;
        return 0;
    }

    // Mirror only the recognised files from a project font directory. The
    // shared asset reader verifies their licence, digests and actual contents.
    static int byteLimit(String prefix, String name, String root) {
        if (prefix.isEmpty() && name.equals(root + ".settings.json")) return 16 * 1024;
        if (prefix.matches("fonts/project-[a-zA-Z0-9_-]{1,56}/")) {
            switch (name) {
                case "regular.otf":
                case "bold.otf":
                case "italic.otf":
                case "math.otf": return 8 * MIB;
                case "permit.json": return 4096;
                case "LICENSE.txt": return 64 * 1024;
            }
        }
        return byteLimit(name);
    }

    private static final class Entry {
        final String id;
        final String name;
        final boolean directory;

        Entry(String id, String name, boolean directory) {
            this.id = id;
            this.name = name;
            this.directory = directory;
        }
    }

    static void choose(Activity activity, Uri tree, Executor io) {
        io.execute(() -> {
            try {
                ProjectFolder project = new ProjectFolder(activity.getContentResolver(), tree);
                String root = DocumentsContract.getTreeDocumentId(tree);
                project.visited.add(root);
                List<Entry> files = project.children(root);
                List<Entry> sources = new ArrayList<>();
                for (Entry file : files) {
                    if (!file.directory && manuscript(file.name)) sources.add(file);
                }
                if (sources.isEmpty()) {
                    throw new IOException("Select a folder containing a Notum or Markdown file.");
                }
                if (sources.size() == 1) {
                    project.open(activity, files, sources.get(0));
                    return;
                }
                sources.sort(Comparator.comparing(file -> file.name));
                String[] names = new String[sources.size()];
                for (int i = 0; i < names.length; i++) names[i] = sources.get(i).name;
                activity.runOnUiThread(() -> {
                    if (activity.isDestroyed() || activity.isFinishing()) {
                        MainActivity.emit("cancelled", "");
                        return;
                    }
                    new AlertDialog.Builder(activity).setTitle("Open in project")
                            .setItems(names, (dialog, which) ->
                                    io.execute(() -> project.open(activity, files, sources.get(which))))
                            .setOnCancelListener(dialog -> MainActivity.emit("cancelled", ""))
                            .show();
                });
            } catch (IOException | RuntimeException ex) {
                MainActivity.emit("error", "Cannot list project. " + ex.getMessage());
            }
        });
    }

    private List<Entry> children(String id) throws IOException {
        Uri uri = DocumentsContract.buildChildDocumentsUriUsingTree(tree, id);
        String[] columns = {Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME,
                Document.COLUMN_MIME_TYPE};
        List<Entry> files = new ArrayList<>();
        Set<String> names = new HashSet<>();
        try (Cursor cursor = resolver.query(uri, columns, null, null, null)) {
            if (cursor == null) throw new IOException("Folder unavailable.");
            if (cursor.getExtras().getBoolean(DocumentsContract.EXTRA_LOADING)) {
                throw new IOException("Folder is still loading. Try again.");
            }
            while (cursor.moveToNext()) {
                String child = cursor.getString(0);
                String name = cursor.getString(1);
                if (child == null || !visited.add(child) || !validName(name) || !names.add(name)) {
                    throw new IOException("Unsafe or duplicate project entry.");
                }
                if (visited.size() > MAX_ENTRIES + 1) {
                    throw new IOException("Choose a project with at most 512 entries.");
                }
                if (!name.startsWith(".")) {
                    files.add(new Entry(child, name, Document.MIME_TYPE_DIR.equals(cursor.getString(2))));
                }
            }
        }
        return files;
    }

    private void open(Context context, List<Entry> files, Entry source) {
        File snapshot = new File(new File(context.getCacheDir(), CACHE), UUID.randomUUID().toString());
        try {
            Uri uri = DocumentsContract.buildDocumentUriUsingTree(tree, source.id);
            String text = Documents.decode(Documents.sourceBytes(resolver, uri));
            if (!snapshot.mkdirs()) throw new IOException("No project cache.");
            mirror(files, source, snapshot, "", 0);

            // A new generation protects exports that are still reading an older
            // snapshot. Reopening the same project refreshes its dependencies.
            SharedPreferences index = context.getSharedPreferences(CACHE, Context.MODE_PRIVATE);
            if (!index.edit().putString(uri.toString(), snapshot.getName()).commit()) {
                throw new IOException("Could not remember project.");
            }
            MainActivity.nativeEvent("opened", uri.toString(), source.name, text);
        } catch (IOException | RuntimeException ex) {
            discard(snapshot);
            MainActivity.emit("error", "Cannot open project. " + ex.getMessage());
        }
    }

    private void mirror(List<Entry> entries, Entry source, File directory,
                        String prefix, int depth) throws IOException {
        if (depth > MAX_DEPTH) throw new IOException("Project exceeds 16 folder levels.");
        byte[] bytes = new byte[16384];
        for (Entry entry : entries) {
            if (entry == source) continue;
            File target = new File(directory, entry.name);
            if (entry.directory) {
                if (!target.mkdir()) throw new IOException("Cannot create a project directory.");
                mirror(children(entry.id), source, target, prefix + entry.name + "/", depth + 1);
                continue;
            }
            int limit = byteLimit(prefix, entry.name, source.name);
            if (limit == 0) continue;
            if (!target.createNewFile()) throw new IOException("Duplicate project filename.");
            Uri uri = DocumentsContract.buildDocumentUriUsingTree(tree, entry.id);
            try (InputStream input = resolver.openInputStream(uri);
                 FileOutputStream output = new FileOutputStream(target)) {
                if (input == null) throw new IOException("Asset unavailable.");
                for (int count; (count = input.read(bytes)) != -1;) {
                    limit -= count;
                    remaining -= count;
                    if (limit < 0) throw new IOException("Project file too large. " + entry.name);
                    if (remaining < 0) throw new IOException("Project dependencies exceed 64 MiB.");
                    output.write(bytes, 0, count);
                }
            }
        }
    }

    static String path(Context context, String uri) {
        if (!DocumentsContract.isTreeUri(Uri.parse(uri))) return "";
        String generation = context.getSharedPreferences(CACHE, Context.MODE_PRIVATE)
                .getString(uri, null);
        if (generation == null || !generation.matches("[a-f0-9-]{36}")) return "";
        File folder = new File(new File(context.getCacheDir(), CACHE), generation);
        return folder.isDirectory() ? folder.getPath() : "";
    }

    // Called once on the serial I/O executor at process start. Older generations
    // are now unreachable even by an export that started before a refresh.
    static void prune(Context context) {
        File root = new File(context.getCacheDir(), CACHE);
        File[] snapshots = root.listFiles();
        if (snapshots == null) return;
        SharedPreferences index = context.getSharedPreferences(CACHE, Context.MODE_PRIVATE);
        Set<String> live = new HashSet<>();
        SharedPreferences.Editor changes = index.edit();
        index.getAll().forEach((uri, generation) -> {
            if (generation instanceof String && ((String) generation).matches("[a-f0-9-]{36}")
                    && new File(root, (String) generation).isDirectory()) {
                live.add((String) generation);
            } else {
                changes.remove(uri);
            }
        });
        changes.apply();
        for (File snapshot : snapshots) {
            if (!live.contains(snapshot.getName())) discard(snapshot);
        }
    }

    private static void discard(File file) {
        File[] entries = file.listFiles();
        if (entries != null) for (File child : entries) discard(child);
        file.delete();
    }
}
