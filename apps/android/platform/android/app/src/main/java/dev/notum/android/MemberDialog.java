package dev.notum.android;

import android.app.AlertDialog;
import android.content.DialogInterface;
import android.graphics.Typeface;
import android.text.InputType;
import android.view.Gravity;
import android.widget.EditText;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.UUID;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** Edit only an included text file from the current, Rust-generated snapshot.
 * A successful build opens a fresh tab. Never write back into a provider or
 * an existing private generation, including when a stale editor returns. */
final class MemberDialog {
    private static final ExecutorService IO = Executors.newSingleThreadExecutor();
    private final MainActivity activity;
    private AlertDialog active;

    MemberDialog(MainActivity activity) { this.activity = activity; }

    static native void fork(byte[] archive, String member, String source, String storage, String key);

    private static final class Entry {
        final String path;
        final int start, end;
        Entry(String path, int start, int end) {
            this.path = path;
            this.start = start;
            this.end = end;
        }
    }

    void choose(byte[] archive) {
        try {
            JSONObject manifest = ProjectFolder.manifest(archive);
            JSONArray files = manifest.getJSONArray("files");
            String root = manifest.getString("root");
            List<Entry> options = new ArrayList<>();
            int offset = 4 + ByteBuffer.wrap(archive).order(ByteOrder.LITTLE_ENDIAN).getInt();
            for (int i = 0; i < files.length(); ++i) {
                JSONObject file = files.getJSONObject(i);
                int size = file.getInt("size");
                if (size < 0 || size > archive.length - offset) throw new JSONException("Bad file size.");
                String path = file.getString("path");
                if (!path.equals(root) && (path.endsWith(".notum") || path.endsWith(".bib") || path.endsWith(".csv"))) {
                    options.add(new Entry(path, offset, offset + size));
                }
                offset += size;
            }
            if (options.isEmpty()) {
                MainActivity.emit("error", "This document has no included chapters, bibliographies or CSV files.");
                return;
            }
            String[] paths = new String[options.size()];
            for (int i = 0; i < paths.length; i++) paths[i] = options.get(i).path;
            active = new AlertDialog.Builder(activity)
                    .setTitle("Edit in a new project copy")
                    .setItems(paths, (dialog, index) -> edit(archive, options.get(index)))
                    .setOnCancelListener(dialog -> cancel()).show();
        } catch (JSONException | RuntimeException ex) {
            MainActivity.emit("error", "Could not read the project. " + ex.getMessage());
        }
    }

    private void edit(byte[] archive, Entry selected) {
        EditText field = new EditText(activity);
        field.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE
                | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        field.setTypeface(Typeface.MONOSPACE);
        field.setGravity(Gravity.TOP);
        field.setMinLines(6);
        field.setMaxLines(18);
        field.setSaveEnabled(false);
        try {
            field.setText(Documents.decode(Arrays.copyOfRange(archive, selected.start, selected.end)));
        } catch (IOException ex) {
            active = null;
            MainActivity.emit("error", "Select a UTF-8 text file.");
            return;
        }
        active = new AlertDialog.Builder(activity)
                .setTitle(selected.path)
                .setMessage("Build a new copy before leaving. The original stays open.")
                .setView(field)
                .setCancelable(false)
                .setNegativeButton("Discard", (dialog, which) -> cancel())
                .setPositiveButton("Build copy", null)
                .show();
        AlertDialog sheet = active;
        sheet.getButton(DialogInterface.BUTTON_POSITIVE).setOnClickListener(button -> {
            String source = field.getText().toString();
            String key = UUID.randomUUID().toString().replace("-", "");
            String storage = activity.getNoBackupFilesDir().getAbsolutePath();
            field.setEnabled(false);
            button.setEnabled(false);
            sheet.getButton(DialogInterface.BUTTON_NEGATIVE).setEnabled(false);
            IO.execute(() -> {
                try {
                    fork(archive, selected.path, source, storage, key);
                    activity.runOnUiThread(() -> {
                        if (active == sheet) {
                            active = null;
                            sheet.dismiss();
                        }
                    });
                } catch (RuntimeException ex) {
                    activity.runOnUiThread(() -> {
                        if (active != sheet) return;
                        field.setEnabled(true);
                        button.setEnabled(true);
                        sheet.getButton(DialogInterface.BUTTON_NEGATIVE).setEnabled(true);
                        field.requestFocus();
                        field.setError(ex.getMessage());
                    });
                }
            });
        });
    }

    private void cancel() {
        active = null;
        MainActivity.emit("cancelled", "");
    }

    void dispose() {
        if (active != null) {
            active.dismiss();
            cancel();
        }
    }
}
