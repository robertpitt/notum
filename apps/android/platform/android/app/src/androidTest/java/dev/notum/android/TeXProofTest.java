package dev.notum.android;

import static org.junit.Assert.*;

import android.app.Instrumentation;
import android.content.Context;
import android.net.Uri;
import androidx.test.platform.app.InstrumentationRegistry;
import java.io.File;
import java.nio.file.Files;
import java.nio.file.StandardOpenOption;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;
import org.junit.Assume;
import org.junit.Test;

/** Optional local, private input, provided only on a disposable emulator. */
public class TeXProofTest {
    @Test public void proveLocalArchives() throws Exception {
        Assume.assumeTrue("yes".equals(InstrumentationRegistry.getArguments().getString("localTex")));
        Instrumentation app = InstrumentationRegistry.getInstrumentation();
        Context context = app.getTargetContext();
        File folder = new File(context.getCacheDir(), "private-tex");
        Uri kit = Uri.fromFile(new File(folder, "test.notum-tex"));
        File[] archives = folder.listFiles((dir, name) -> name.endsWith(".zip"));
        assertNotNull(archives);
        assertTrue(archives.length > 0);
        File broken = File.createTempFile("invalid", ".notum-tex", folder);
        try {
            Files.write(broken.toPath(), new byte[]{1});
            reject(app, Uri.fromFile(archives[0]), Uri.fromFile(broken), false);
            reject(app, Uri.fromFile(archives[0]), kit, true);
        } finally {
            Files.deleteIfExists(broken.toPath());
        }
        for (File archive : archives) {
            CountDownLatch complete = new CountDownLatch(1);
            AtomicReference<String> issue = new AtomicReference<>();
            AtomicReference<byte[]> output = new AtomicReference<>();
            AtomicReference<OfflineTeX> worker = new AtomicReference<>();
            app.runOnMainSync(() -> worker.set(new OfflineTeX(context, Uri.fromFile(archive), kit, (bytes, error) -> {
                output.set(bytes);
                issue.set(error);
                complete.countDown();
            })));
            assertTrue(archive.getName(), complete.await(130, TimeUnit.SECONDS));
            assertNull(archive.getName(), issue.get());
            assertNotNull(output.get());
            assertTrue(output.get().length > 200);
            Files.write(new File(folder, archive.getName().replace(".zip", ".json")).toPath(),
                        worker.get().report().getBytes(java.nio.charset.StandardCharsets.UTF_8),
                        StandardOpenOption.CREATE_NEW);
            Files.write(new File(folder, archive.getName().replace(".zip", ".pdf")).toPath(),
                        output.get(), StandardOpenOption.CREATE_NEW);
        }
    }

    private static void reject(Instrumentation app, Uri archive, Uri kit, boolean cancel) throws Exception {
        CountDownLatch complete = new CountDownLatch(1);
        AtomicInteger calls = new AtomicInteger();
        AtomicReference<byte[]> output = new AtomicReference<>();
        AtomicReference<String> issue = new AtomicReference<>();
        app.runOnMainSync(() -> {
            OfflineTeX worker = new OfflineTeX(app.getTargetContext(), archive, kit, (bytes, error) -> {
                calls.incrementAndGet();
                output.set(bytes);
                issue.set(error);
                complete.countDown();
            });
            if (cancel) worker.cancel();
        });
        assertTrue("TeX failure response", complete.await(30, TimeUnit.SECONDS));
        app.waitForIdleSync();
        assertEquals(1, calls.get());
        assertNull(output.get());
        assertNotNull(issue.get());
        if (cancel) assertEquals("Cancelled", issue.get());
        else assertTrue(issue.get(), issue.get().contains("valid .notum-tex kit"));
    }
}
