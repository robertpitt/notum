package dev.notum.android;

import static android.view.KeyEvent.*;

import android.app.AlertDialog;
import android.content.Context;
import android.content.SharedPreferences;
import android.view.KeyEvent;

/** Physical keyboard bindings, scoped to this app and independent of the current document. */
final class Shortcuts {
    // Ctrl (or Command) is required. Android key codes fit in the low 16 bits.
    private static final int SHIFT = 1 << 16;
    private static final int ALT = 1 << 17;

    private enum Binding {
        NEW("new", "New document", KEYCODE_N),
        OPEN("open", "Open", KEYCODE_O),
        SAVE("save", "Save", KEYCODE_S),
        SAVE_AS("saveAs", "Save as", SHIFT | KEYCODE_S),
        CLOSE("close", "Close document", KEYCODE_W),
        NEXT("nextTab", "Next tab", KEYCODE_TAB),
        PREVIOUS("previousTab", "Previous tab", SHIFT | KEYCODE_TAB),
        ACTIONS("commands", "Actions", KEYCODE_K),
        WRITE("write", "Write", KEYCODE_1),
        SPLIT("split", "Split", KEYCODE_2),
        READ("read", "Read", KEYCODE_3),
        LARGER("larger", "Increase text size", KEYCODE_EQUALS),
        SMALLER("smaller", "Decrease text size", KEYCODE_MINUS),
        RESET("reset", "Reset text size", KEYCODE_0),
        BOLD("bold", "Bold", KEYCODE_B),
        ITALIC("italic", "Italic", KEYCODE_I),
        FIND("find", "Find", KEYCODE_F),
        REPLACE("replace", "Find and replace", ALT | KEYCODE_F),
        GO("go", "Go to line", KEYCODE_G);

        final String action, title;
        final int original;

        Binding(String action, String title, int original) {
            this.action = action;
            this.title = title;
            this.original = original;
        }
    }

    private final SharedPreferences keys;

    Shortcuts(Context context) {
        keys = context.getSharedPreferences("shortcuts", Context.MODE_PRIVATE);
    }

    private static int chord(KeyEvent event) {
        int key = event.getKeyCode();
        if (key == KEYCODE_PLUS || key == KEYCODE_EQUALS) key = KEYCODE_EQUALS;
        else if (event.isShiftPressed()) key |= SHIFT;
        if (event.isAltPressed()) key |= ALT;
        return key;
    }

    private int get(Binding command) {
        return keys.getInt(command.action, command.original);
    }

    private Binding owner(int key) {
        for (Binding command : Binding.values()) {
            if (get(command) == key) return command;
        }
        return null;
    }

    String action(KeyEvent event) {
        Binding binding = owner(chord(event));
        return binding == null ? null : binding.action;
    }

    private static String label(int key) {
        String name = keyCodeToString(key & 0xffff).replace("KEYCODE_", "");
        if (name.equals("EQUALS")) name = "+";
        if (name.equals("MINUS")) name = "−";
        return "Ctrl+" + ((key & ALT) != 0 ? "Alt+" : "")
                + ((key & SHIFT) != 0 ? "Shift+" : "") + name;
    }

    void show(Context context) {
        Binding[] commands = Binding.values();
        String[] labels = new String[commands.length];
        for (int i = 0; i < labels.length; i++) {
            labels[i] = commands[i].title + "    " + label(get(commands[i]));
        }
        new AlertDialog.Builder(context)
                .setTitle("Keyboard shortcuts")
                .setItems(labels, (d, index) -> record(context, commands[index]))
                .setNeutralButton("Reset all", (d, which) -> {
                    keys.edit().clear().apply();
                    show(context);
                })
                .setNegativeButton("Done", null)
                .show();
    }

    private void record(Context context, Binding command) {
        int[] pending = {get(command)};
        AlertDialog dialog = new AlertDialog.Builder(context)
                .setTitle(command.title)
                .setMessage("Press Ctrl or Command with a key.\nCurrent shortcut   " + label(pending[0]))
                .setPositiveButton("Save", (d, which) -> {
                    keys.edit().putInt(command.action, pending[0]).apply();
                    show(context);
                })
                .setNegativeButton("Cancel", (d, which) -> show(context))
                .create();
        dialog.setOnKeyListener((d, key, event) -> {
            if (isModifierKey(key) || !(event.isCtrlPressed() || event.isMetaPressed())) return false;
            if (event.getAction() != ACTION_DOWN) return true;
            int candidate = chord(event);
            Binding taken = owner(candidate);
            String error = null;
            if (reserved(candidate)) error = "Reserved for system or text editing.";
            else if (taken != null && taken != command) error = "Already used by " + taken.title + ".";
            else pending[0] = candidate;
            dialog.setMessage(error == null ? label(candidate) : error + " Try another shortcut.");
            dialog.getButton(AlertDialog.BUTTON_POSITIVE).setEnabled(error == null);
            return true;
        });
        dialog.show();
    }

    private static boolean reserved(int key) {
        switch (key) {
            case KEYCODE_A: case KEYCODE_C: case KEYCODE_V: case KEYCODE_X: case KEYCODE_Y:
            case KEYCODE_Z: case SHIFT | KEYCODE_Z: case SHIFT | KEYCODE_K: case KEYCODE_L:
            case KEYCODE_SLASH:
                return true;
        }
        int code = key & 0xffff;
        return !(code >= KEYCODE_A && code <= KEYCODE_Z || code >= KEYCODE_0 && code <= KEYCODE_9
                || code == KEYCODE_EQUALS || code == KEYCODE_MINUS || code == KEYCODE_TAB);
    }
}
