package dev.notum.android;

import android.app.AlertDialog;
import android.content.ContentResolver;
import android.content.Intent;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import java.io.IOException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicLong;

/** Three selected copies, one immutable comparison and a fresh output. */
final class MergeDialog {
    private static final int BASE = 60;
    private static final int LOCAL = 61;
    private static final int INCOMING = 62;
    private static final ExecutorService IO = Executors.newSingleThreadExecutor();
    private static final AtomicLong NEXT = new AtomicLong();
    // Only picker results survive activity recreation, never an Activity.
    private static Uri base;
    private static Uri local;
    private final MainActivity activity;
    private long review;

    static native String compare(long id, int base, int local, int incoming);
    static native byte[] resolve(long id, int choice);

    MergeDialog(MainActivity activity) { this.activity = activity; }

    void start() {
        base = local = null;
        choose(BASE, "Choose the shared original", "Export your open edits first. Choose the common .notum-project "
                + "file, then your local copy and the incoming copy. The result is saved separately.");
    }

    private void choose(int request, String title, String message) {
        new AlertDialog.Builder(activity)
                .setTitle(title).setMessage(message)
                .setNegativeButton("Cancel", (dialog, which) -> cancel())
                .setOnCancelListener(dialog -> cancel())
                .setPositiveButton("Choose…", (dialog, which) -> {
                    try {
                        activity.startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT)
                                .addCategory(Intent.CATEGORY_OPENABLE).setType("*/*")
                                .putExtra(Intent.EXTRA_LOCAL_ONLY, true), request);
                    } catch (RuntimeException ex) {
                        base = local = null;
                        MainActivity.emit("error", "Cannot open the project picker.");
                    }
                }).show();
    }

    private void cancel() {
        base = local = null;
        if (review != 0) {
            long id = review;
            review = 0;
            IO.execute(() -> resolve(id, 0));
        }
        MainActivity.emit("cancelled", "");
    }

    boolean result(int request, int result, Intent intent) {
        if (request < BASE || request > INCOMING) return false;
        Uri file = intent == null ? null : intent.getData();
        if (result != MainActivity.RESULT_OK || file == null || !"content".equals(file.getScheme())) {
            cancel();
        } else if (request == BASE) {
            base = file;
            choose(LOCAL, "Choose your local version", "Select a .notum-project with your edits.");
        } else if (request == LOCAL && base != null) {
            local = file;
            choose(INCOMING, "Choose the incoming version", "Select your collaborator’s .notum-project.");
        } else if (request == INCOMING && base != null && local != null) {
            inspect(base, local, file);
            base = local = null;
        } else cancel();
        return true;
    }

    private void inspect(Uri original, Uri current, Uri incoming) {
        long id = NEXT.incrementAndGet();
        review = id;
        ContentResolver resolver = activity.getContentResolver();
        IO.execute(() -> {
            try (ParcelFileDescriptor a = resolver.openFileDescriptor(original, "r");
                 ParcelFileDescriptor b = resolver.openFileDescriptor(current, "r");
                 ParcelFileDescriptor c = resolver.openFileDescriptor(incoming, "r")) {
                if (a == null || b == null || c == null) throw new IOException("Missing project.");
                String summary = compare(id, a.getFd(), b.getFd(), c.getFd());
                activity.runOnUiThread(() -> {
                    if (review != id || activity.isDestroyed() || activity.isFinishing()) {
                        IO.execute(() -> resolve(id, 0));
                        return;
                    }
                    explain(summary);
                });
            } catch (IOException | RuntimeException ex) {
                failed(id, ex);
            }
        });
    }

    private void failed(long id, Exception error) {
        activity.runOnUiThread(() -> {
            if (review != id) return;
            review = 0;
            MainActivity.emit("error", "Could not combine copies. " + error.getMessage());
        });
    }

    private void explain(String summary) {
        boolean conflicts = summary.startsWith("1");
        String details = summary.substring(1);
        AlertDialog.Builder popup = new AlertDialog.Builder(activity)
                .setTitle("Compare project copies")
                .setNegativeButton("Cancel", (dialog, which) -> cancel())
                .setOnCancelListener(dialog -> cancel());
        if (conflicts) {
            details += "\n\nKeep all one-sided changes and choose one version for every conflicting file.";
            popup.setNeutralButton("Keep local", (dialog, which) -> save(2))
                    .setPositiveButton("Use incoming", (dialog, which) -> save(3));
        } else popup.setPositiveButton("Combine", (dialog, which) -> save(1));
        popup.setMessage(details).show();
    }

    private void save(int choice) {
        long id = review;
        IO.execute(() -> {
            try {
                byte[] data = resolve(id, choice);
                activity.runOnUiThread(() -> {
                    if (review != id || activity.isDestroyed() || activity.isFinishing()) return;
                    review = 0;
                    Documents.write(activity, "", "Combined.notum-project", "application/octet-stream", data, null);
                });
            } catch (RuntimeException ex) {
                failed(id, ex);
            }
        });
    }

    void dispose() {
        if (review != 0) cancel();
    }
}
