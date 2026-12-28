package dev.notum.android;

import android.content.ClipData;
import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import androidx.core.content.FileProvider;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.util.concurrent.TimeUnit;

/** Publish just the requested output to a recipient selected by the user. */
final class SharedExports {
    private SharedExports() {}

    static Intent prepare(Context context, String name, String mime, byte[] data) throws IOException {
        String suffix;
        switch (mime) {
            case "application/pdf": suffix = ".pdf"; break;
            case "image/svg+xml": suffix = ".svg"; break;
            case "image/png": suffix = ".png"; break;
            case "text/html": suffix = ".html"; break;
            default: throw new IOException("Unsupported export type.");
        }
        File folder = new File(context.getCacheDir(), "notum-exports");
        if (!folder.isDirectory() && !folder.mkdir()) throw new IOException("No export cache.");
        File[] previous = folder.listFiles();
        long expired = System.currentTimeMillis() - TimeUnit.DAYS.toMillis(1);
        if (previous != null) {
            for (File file : previous) {
                if (file.lastModified() < expired) file.delete();
            }
        }
        // Provider display names are untrusted. They never become filesystem paths.
        String title = name.replaceAll("[/\\\\:\\p{Cntrl}]", "_");
        if (!title.endsWith(suffix) || title.length() > 160) title = "Notum" + suffix;
        File output = File.createTempFile("export-", suffix, folder);
        try (FileOutputStream stream = new FileOutputStream(output)) {
            stream.write(data);
        } catch (IOException failure) {
            output.delete();
            throw failure;
        }
        Uri uri = FileProvider.getUriForFile(context, context.getPackageName() + ".exports",
                output, title);
        Intent share = new Intent(Intent.ACTION_SEND).setType(mime)
                .putExtra(Intent.EXTRA_TITLE, title)
                .putExtra(Intent.EXTRA_STREAM, uri)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        share.setClipData(ClipData.newUri(context.getContentResolver(), title, uri));
        return share;
    }
}
