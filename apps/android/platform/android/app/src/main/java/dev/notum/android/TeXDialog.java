package dev.notum.android;

import android.app.AlertDialog;
import android.content.Intent;
import android.net.Uri;

/** Two file pickers, followed by one explicit consent for an offline proof. */
final class TeXDialog {
    private static final int ARCHIVE = 46;
    private static final int KIT = 47;
    // The foreground file operation belongs to GPUI across picker rotation.
    // Only hold the URI, never a view, stream, or activity, through rotation.
    private static Uri selected;
    private final MainActivity activity;
    private OfflineTeX proof;
    private AlertDialog progress;

    TeXDialog(MainActivity activity) { this.activity = activity; }

    void start() {
        selected = null;
        pick(ARCHIVE);
    }

    private void pick(int request) {
        try {
            activity.startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT)
                    .addCategory(Intent.CATEGORY_OPENABLE)
                    .setType(request == ARCHIVE ? "application/zip" : "*/*")
                    .putExtra(Intent.EXTRA_LOCAL_ONLY, true), request);
        } catch (RuntimeException ex) {
            selected = null;
            MainActivity.emit("error", "Cannot open local TeX inputs.");
        }
    }

    private void cancel() {
        selected = null;
        MainActivity.emit("cancelled", "");
    }

    boolean result(int request, int result, Intent intent) {
        if (request != ARCHIVE && request != KIT) return false;
        Uri file = intent == null ? null : intent.getData();
        if (result != MainActivity.RESULT_OK || file == null || !"content".equals(file.getScheme())) {
            cancel();
        } else if (request == ARCHIVE) {
            selected = file;
            new AlertDialog.Builder(activity)
                    .setTitle("Select a private TeX kit")
                    .setMessage("This runs the chosen LaTeX ZIP locally with XeTeX and BibTeX. "
                            + "Use only a trusted .notum-tex kit up to 96 MiB. "
                            + "The ZIP must contain main.tex and use uncompressed files up to 32 MiB in total.")
                    .setNegativeButton("Cancel", (dialog, which) -> cancel())
                    .setOnCancelListener(dialog -> cancel())
                    .setPositiveButton("Choose kit and run", (dialog, which) -> pick(KIT))
                    .show();
        } else if (selected != null) {
            Uri archive = selected;
            selected = null;
            run(archive, file);
        } else cancel();
        return true;
    }

    private void run(Uri zip, Uri kit) {
        progress = new AlertDialog.Builder(activity).setTitle("Running LaTeX on this device")
                .setMessage("Please keep Notum open. This proof can take a minute.")
                .setNegativeButton("Cancel", (dialog, which) -> dispose())
                .setOnCancelListener(dialog -> dispose())
                .show();
        try {
            proof = new OfflineTeX(activity, zip, kit, (pdf, error) -> {
                progress.dismiss();
                String report = proof.report();
                proof = null;
                if (activity.isFinishing() || activity.isDestroyed() || "Cancelled".equals(error)) cancel();
                else if (error != null) MainActivity.emit("error", error);
                else review(pdf, report);
            });
        } catch (RuntimeException ex) {
            progress.dismiss();
            MainActivity.emit("error", "A current Android WebView is required for local TeX.");
        }
    }

    private void review(byte[] pdf, String report) {
        Runnable save = () -> Documents.write(activity, "", "LaTeX-proof.pdf", "application/pdf", pdf, null);
        try {
            org.json.JSONObject summary = new org.json.JSONObject(report);
            StringBuilder warnings = new StringBuilder();
            for (String type : new String[]{"issues", "warnings"}) {
                org.json.JSONArray lines = summary.getJSONArray(type);
                for (int i = 0; i < lines.length(); i++) warnings.append(lines.getString(i)).append("\n");
            }
            if (warnings.length() == 0) save.run();
            else new AlertDialog.Builder(activity)
                    .setTitle("Review LaTeX warnings")
                    .setMessage(warnings.toString())
                    .setNegativeButton("Cancel", (dialog, which) -> cancel())
                    .setOnCancelListener(dialog -> cancel())
                    .setPositiveButton("Save proof", (dialog, which) -> save.run())
                    .show();
        } catch (org.json.JSONException ex) {
            MainActivity.emit("error", "Cannot read LaTeX diagnostics.");
        }
    }

    void dispose() {
        if (proof != null) proof.cancel();
    }
}
