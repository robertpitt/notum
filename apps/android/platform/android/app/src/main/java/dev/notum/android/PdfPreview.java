package dev.notum.android;

import android.graphics.Bitmap;
import android.graphics.Color;
import android.graphics.Matrix;
import android.graphics.pdf.PdfRenderer;
import android.os.ParcelFileDescriptor;
import java.io.File;
import java.io.IOException;
import java.io.RandomAccessFile;
import java.nio.ByteBuffer;
import java.nio.file.Files;

/** Owned by the Rust preview worker, never used to open arbitrary PDFs. */
final class PdfPreview implements AutoCloseable {
    private final PdfRenderer renderer;

    PdfPreview(File cache, byte[] bytes) throws IOException {
        // PdfRenderer requires a seekable descriptor. Unlink the empty file
        // before writing any manuscript data. The descriptor keeps it alive.
        File file = File.createTempFile("notum-", ".pdf", cache);
        try (RandomAccessFile data = new RandomAccessFile(file, "rw")) {
            Files.delete(file.toPath());
            data.write(bytes);
            data.seek(0);
            ParcelFileDescriptor fd = ParcelFileDescriptor.dup(data.getFD());
            try {
                renderer = new PdfRenderer(fd); // Takes ownership on success.
            } catch (IOException | RuntimeException error) {
                fd.close();
                throw error;
            }
        }
    }

    byte[] page(int index, int width, int height, int pageWidth, int pageHeight, int x, int y) {
        try (PdfRenderer.Page page = renderer.openPage(index)) {
            Bitmap bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888);
            try {
                bitmap.eraseColor(Color.WHITE);
                Matrix transform = new Matrix();
                transform.setScale((float) pageWidth / page.getWidth(), (float) pageHeight / page.getHeight());
                transform.postTranslate(-x, -y);
                page.render(bitmap, null, transform, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY);
                // ARGB_8888's native byte order on ARM64 is RGBA.
                byte[] bytes = new byte[bitmap.getByteCount()];
                bitmap.copyPixelsToBuffer(ByteBuffer.wrap(bytes));
                return bytes;
            } finally {
                bitmap.recycle();
            }
        }
    }

    @Override
    public void close() {
        renderer.close();
    }
}
