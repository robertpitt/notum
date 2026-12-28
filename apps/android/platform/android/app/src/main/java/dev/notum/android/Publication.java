package dev.notum.android;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.ContentResolver;
import android.content.Intent;
import android.net.Uri;
import android.text.InputType;
import android.widget.EditText;
import android.widget.LinearLayout;
import java.io.IOException;
import org.json.JSONException;
import org.json.JSONObject;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** Transient PDF settings. The application owns one file operation at a time. */
final class Publication {
    private static final int RGB = 40;
    private static final int PRINTER = 41;
    private static final ExecutorService IO = Executors.newSingleThreadExecutor();
    // Keep only values across picker rotation. Never retain an Activity or profile bytes.
    private static Publication pending;
    private final String title;
    private final String condition;
    private final double bleed;
    private final String approved;
    private Uri rgb;

    private static native void nativeSettings(String title, String condition, double bleed,
                                               byte[] rgb, byte[] cmyk, String approved);

    private Publication(String title, String condition, double bleed, String approved) {
        this.approved = approved;
        this.title = title;
        this.condition = condition;
        this.bleed = bleed;
    }

    private static EditText field(LinearLayout parent, String hint) {
        EditText input = new EditText(parent.getContext());
        input.setSingleLine();
        input.setHint(hint);
        parent.addView(input);
        return input;
    }

    // The native reader validates this JSON. Pass the exact approved value
    // back for comparison against a fresh snapshot, even after a picker.
    static String describe(JSONObject request) throws JSONException {
        StringBuilder summary = new StringBuilder();
        org.json.JSONArray formats = request.getJSONArray("formats");
        boolean latex = false;
        for (int i = 0; i < formats.length(); ++i) {
            String format = formats.getString(i);
            if (i > 0) summary.append(", ");
            summary.append(format);
            latex |= format.startsWith("latex");
        }
        if (!request.isNull("title")) summary.append("\n\nTitle: ").append(request.getString("title"));
        if (latex) {
            summary.append("\n\nLaTeX: ").append(request.isNull("template") ? "article" : request.getString("template"));
            if (request.optBoolean("split")) summary.append("\nSplit source files");
            if (request.optBoolean("anonymous")) summary.append("\nAnonymous submission — check for identifying details.");
        }
        if (!request.isNull("condition")) {
            summary.append("\n\nPrinter: ").append(request.getString("condition"))
                    .append(" · ").append(request.getDouble("bleed_mm")).append(" mm bleed");
        }
        if (!request.isNull("rgb_sha256")) summary.append("\n\nRGB SHA-256: ").append(request.getString("rgb_sha256"));
        if (!request.isNull("printer_sha256")) summary.append("\n\nPrinter SHA-256: ").append(request.getString("printer_sha256"));
        return summary.append("\n\nBuild a local ZIP up to 64 MiB. Validate specialist PDFs independently.").toString();
    }

    private static void review(Activity activity, String approved) throws JSONException {
        JSONObject request = new JSONObject(approved);
        boolean colors = !request.isNull("rgb_sha256");
        String printer = request.isNull("condition") ? "" : request.getString("condition");
        new AlertDialog.Builder(activity)
                .setTitle("Review project outputs")
                .setMessage(describe(request))
                .setNegativeButton("Cancel", (dialog, which) -> MainActivity.emit("cancelled", ""))
                .setOnCancelListener(dialog -> MainActivity.emit("cancelled", ""))
                .setPositiveButton(colors ? "Choose RGB" : "Build ZIP", (dialog, which) -> {
                    if (colors) {
                        pending = new Publication("", printer, 0, approved);
                        pick(activity, RGB);
                    } else {
                        nativeSettings("", "", 0, new byte[0], new byte[0], approved);
                    }
                }).show();
    }

    static void ask(Activity activity, String type, String request) {
        if (type.equals("requested.zip")) {
            try {
                review(activity, request);
            } catch (JSONException ex) {
                MainActivity.emit("error", "Could not inspect shared project settings.");
            }
            return;
        }
        boolean proof = type.equals("proof.pdf");
        boolean ua = type.equals("ua1.pdf");
        LinearLayout fields = new LinearLayout(activity);
        fields.setOrientation(LinearLayout.VERTICAL);
        EditText title = field(fields, "Publication title");
        EditText condition = proof ? field(fields, "Printing condition") : null;
        EditText bleed = proof ? field(fields, "Bleed inside each edge (mm)") : null;
        if (proof) bleed.setInputType(InputType.TYPE_CLASS_NUMBER | InputType.TYPE_NUMBER_FLAG_DECIMAL);
        new AlertDialog.Builder(activity)
                .setTitle(proof ? "Print proof" : ua ? "PDF/UA-1" : "PDF/A-2u")
                .setMessage(proof ? "Choose the RGB profile first, then the printer CMYK profile. Check the proof with your printer."
                        : "Validate the exported file independently before publication.")
                .setView(fields)
                .setNegativeButton("Cancel", (dialog, which) -> MainActivity.emit("cancelled", ""))
                .setOnCancelListener(dialog -> MainActivity.emit("cancelled", ""))
                .setPositiveButton(ua ? "Export" : "Choose RGB", (dialog, which) -> {
                    String name = title.getText().toString().trim();
                    String press = proof ? condition.getText().toString().trim() : "";
                    double mm = 0;
                    if (proof) {
                        try {
                            mm = Double.parseDouble(bleed.getText().toString().trim().replace(',', '.'));
                        } catch (NumberFormatException ex) {
                            mm = Double.NaN;
                        }
                    }
                    if (name.isEmpty() || (proof && (press.isEmpty() || !(mm > 0) || !Double.isFinite(mm)))) {
                        MainActivity.emit("error", "Complete all fields and use positive bleed for print.");
                    } else if (ua) {
                        nativeSettings(name, "", 0, new byte[0], new byte[0], "");
                    } else {
                        pending = new Publication(name, press, mm, "");
                        pick(activity, RGB);
                    }
                }).show();
    }

    private static void pick(Activity activity, int request) {
        try {
            activity.startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT)
                    .addCategory(Intent.CATEGORY_OPENABLE).setType("*/*")
                    .putExtra(Intent.EXTRA_LOCAL_ONLY, true), request);
        } catch (RuntimeException ex) {
            pending = null;
            MainActivity.emit("error", "Could not open the ICC profile picker.");
        }
    }

    static boolean result(Activity activity, int request, int result, Intent data) {
        if (request != RGB && request != PRINTER) return false;
        Publication job = pending;
        if (job == null) return true;
        Uri file = data == null ? null : data.getData();
        pending = null;
        if (result != Activity.RESULT_OK || file == null) {
            MainActivity.emit("cancelled", "");
            return true;
        }
        if (request == RGB) {
            job.rgb = file;
            if (!job.condition.isEmpty()) {
                pending = job;
                pick(activity, PRINTER);
                return true;
            }
        }
        ContentResolver resolver = activity.getApplicationContext().getContentResolver();
        IO.execute(() -> {
            try {
                byte[] input = Documents.sourceBytes(resolver, job.rgb);
                byte[] printer = request == PRINTER ? Documents.sourceBytes(resolver, file) : new byte[0];
                nativeSettings(job.title, job.condition, job.bleed, input, printer, job.approved);
            } catch (IOException | RuntimeException ex) {
                MainActivity.emit("error", "Could not read ICC profiles. " + ex.getMessage());
            }
        });
        return true;
    }
}
