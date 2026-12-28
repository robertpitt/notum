package dev.notum.android;

import android.content.Context;
import android.os.Handler;
import android.os.Looper;
import android.util.AtomicFile;
import android.util.Log;

import java.io.BufferedInputStream;
import java.io.BufferedOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.File;
import java.io.FileNotFoundException;
import java.io.FileOutputStream;
import java.io.IOException;
import java.util.Arrays;
import java.util.Comparator;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.function.Consumer;

/** Session data is authoritative. A stale or absent history can never replace the source. */
final class HistoryStore {
    private static final ExecutorService IO = Executors.newSingleThreadExecutor();
    private static final Handler UI = new Handler(Looper.getMainLooper());
    private static final LinkedHashMap<Long, HistoryStore> recent = new LinkedHashMap<>();
    private static final ConcurrentHashMap<Long, HistoryStore> pending = new ConcurrentHashMap<>();
    private static File directory;
    private final String source;
    private final EditHistory history;

    private HistoryStore(String source, EditHistory history) {
        this.source = source;
        this.history = new EditHistory(history);
    }

    static void init(Context context) {
        if (directory != null) return;
        directory = new File(context.getNoBackupFilesDir(), "editor-history");
        IO.execute(() -> {
            if (!directory.isDirectory() && !directory.mkdirs()) Log.w("Notum", "No history directory");
            prune();
        });
    }

    private static AtomicFile file(long id) {
        return new AtomicFile(new File(directory, Long.toHexString(id) + ".undo"));
    }

    private static void prune() {
        File[] files = directory.listFiles((dir, name) -> name.endsWith(".undo"));
        if (files == null || files.length <= 32) return;
        Arrays.sort(files, Comparator.comparingLong(File::lastModified));
        for (int i = 0; i < files.length - 32; i++) new AtomicFile(files[i]).delete();
    }

    static void forget(long id) {
        recent.remove(id);
        pending.remove(id);
        IO.execute(() -> file(id).delete());
    }

    static void retain(long[] open) {
        HashSet<Long> ids = new HashSet<>();
        for (long id : open) ids.add(id);
        recent.keySet().retainAll(ids);
        pending.keySet().retainAll(ids);
        IO.execute(() -> {
            File[] files = directory.listFiles();
            if (files == null) return;
            HashSet<String> keep = new HashSet<>();
            for (long id : ids) keep.add(Long.toHexString(id) + ".undo");
            for (File f : files) {
                String name = f.getName();
                if (name.endsWith(".undo") && !keep.contains(name)) new AtomicFile(f).delete();
            }
        });
    }

    static void load(long id, String source, Consumer<EditHistory> ready) {
        HistoryStore cached = recent.get(id);
        if (cached != null && source.equals(cached.source)) {
            ready.accept(new EditHistory(cached.history));
            return;
        }
        IO.execute(() -> {
            AtomicFile f = file(id);
            EditHistory result;
            try (DataInputStream in = new DataInputStream(new BufferedInputStream(f.openRead()))) {
                result = EditHistory.read(in, source);
            } catch (FileNotFoundException missing) {
                result = null;
            } catch (IOException invalid) {
                f.delete();
                result = null;
            }
            EditHistory restored = result;
            UI.post(() -> ready.accept(restored));
        });
    }

    static void save(long id, String source, EditHistory edits) {
        HistoryStore state = new HistoryStore(source, edits);
        recent.remove(id);
        // Avoid retaining full copies of large manuscripts on mobile.
        if (source.length() <= 512 * 1024) recent.put(id, state);
        while (recent.size() > 4) recent.remove(recent.keySet().iterator().next());
        pending.put(id, state);
        IO.execute(() -> {
            if (!pending.remove(id, state)) return;
            AtomicFile f = file(id);
            FileOutputStream stream = null;
            try {
                stream = f.startWrite();
                DataOutputStream out = new DataOutputStream(new BufferedOutputStream(stream));
                state.history.write(out, state.source);
                out.flush();
                f.finishWrite(stream);
                prune();
            } catch (IOException error) {
                if (stream != null) f.failWrite(stream);
                Log.w("Notum", "Unable to save editor history", error);
            }
        });
    }
}
