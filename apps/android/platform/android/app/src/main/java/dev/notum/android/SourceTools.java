package dev.notum.android;

import android.graphics.Typeface;
import android.util.TypedValue;
import android.view.ActionMode;
import android.view.Gravity;
import android.view.Menu;
import android.view.MenuItem;
import android.widget.HorizontalScrollView;
import android.widget.LinearLayout;
import android.widget.TextView;

/** Accessory keys and additions to Android's native selection toolbar. */
final class SourceTools extends HorizontalScrollView {
    private final LinearLayout keys;
    private final SourceEditor editor;
    private final TextView undo, redo;

    SourceTools(SourceEditor editor) {
        super(editor.getContext());
        this.editor = editor;
        setBackgroundColor(0xfff2f2f8);
        setHorizontalScrollBarEnabled(false);
        setFocusable(false);
        keys = new LinearLayout(getContext());
        addView(keys);
        undo = key("↶", "Undo", "undo", "");
        redo = key("↷", "Redo", "redo", "");
        key("@", "Insert command marker", "insert", "@");
        key("{ }", "Wrap in braces", "pair", "{}");
        key("**", "Bold", "wrap", "**");
        key("*", "Italic", "wrap", "*");
        key("$", "Inline equation", "pair", "$$");
        key("[ ]", "Wrap in brackets", "pair", "[]");
        key("( )", "Wrap in parentheses", "pair", "()");
        key("#", "Insert heading marker", "insert", "# ");
        key("//", "Toggle comment", "toggleComment", "");
        key("⇥", "Next field or indent", "tab", "");
        key("Fold", "Toggle block folding", "fold", "");
        key("Expand", "Expand all blocks", "unfoldAll", "");
    }

    private TextView key(String title, String description, String action, String value) {
        TextView key = new TextView(getContext());
        key.setText(title);
        key.setContentDescription(description);
        key.setTextSize(TypedValue.COMPLEX_UNIT_SP, title.startsWith("↶") || title.startsWith("↷") ? 22 : 15);
        key.setTypeface(Typeface.MONOSPACE, Typeface.BOLD);
        key.setTextColor(0xff5139bd);
        key.setGravity(Gravity.CENTER);
        key.setSingleLine();
        int unit = Math.round(8 * getResources().getDisplayMetrics().density);
        key.setMinWidth(unit * 6);
        key.setPadding(unit, 0, unit, 0);
        TypedValue ripple = new TypedValue();
        if (getContext().getTheme().resolveAttribute(android.R.attr.selectableItemBackground, ripple, true)) {
            key.setBackgroundResource(ripple.resourceId);
        }
        key.setOnClickListener(v -> editor.command(action, value, 0, 0));
        keys.addView(key, LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.MATCH_PARENT);
        return key;
    }

    void update(EditHistory history) {
        undo.setEnabled(history.canApply(false));
        undo.setAlpha(undo.isEnabled() ? 1 : .35f);
        redo.setEnabled(history.canApply(true));
        redo.setAlpha(redo.isEnabled() ? 1 : .35f);
    }

    static ActionMode.Callback selection(SourceEditor editor) {
        return new ActionMode.Callback() {
            private MenuItem bold, italic, comment, fold;

            @Override public boolean onCreateActionMode(ActionMode mode, Menu menu) {
                bold = menu.add("Bold");
                italic = menu.add("Italic");
                comment = menu.add("Toggle comment");
                fold = menu.add("Toggle fold");
                return true;
            }

            @Override public boolean onPrepareActionMode(ActionMode mode, Menu menu) {
                return false;
            }

            @Override public boolean onActionItemClicked(ActionMode mode, MenuItem item) {
                if (item != bold && item != italic && item != comment && item != fold) return false;
                int a = editor.getSelectionStart(), b = editor.getSelectionEnd();
                mode.finish();
                editor.setSelection(a, b);
                if (item == bold || item == italic) editor.command("wrap", item == bold ? "**" : "*", 0, 0);
                else editor.command(item == fold ? "fold" : "toggleComment", "", 0, 0);
                return true;
            }

            @Override public void onDestroyActionMode(ActionMode mode) {}
        };
    }
}
