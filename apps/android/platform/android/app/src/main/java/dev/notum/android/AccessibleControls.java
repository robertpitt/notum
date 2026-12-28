package dev.notum.android;

import android.graphics.Rect;
import android.os.Bundle;
import android.view.View;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityManager;
import android.widget.Button;

import androidx.core.view.ViewCompat;
import androidx.core.view.accessibility.AccessibilityNodeInfoCompat;
import androidx.customview.widget.ExploreByTouchHelper;

import org.json.JSONArray;
import org.json.JSONException;
import java.util.ArrayList;
import java.util.List;

/** The virtual children follow the actual clipped GPUI bounds in surface pixels. */
final class AccessibleControls extends ExploreByTouchHelper {
    private final AccessibilityManager manager;
    private final AccessibilityManager.AccessibilityStateChangeListener listener = this::enable;
    private final AccessibilityManager.TouchExplorationStateChangeListener exploration = this::explore;
    private final List<Control> controls = new ArrayList<>();

    private static final class Control {
        final String name;
        final Rect bounds;
        final boolean button;
        Control(JSONArray row) throws JSONException {
            name = row.getString(0);
            JSONArray b = row.getJSONArray(1);
            bounds = new Rect(b.getInt(0), b.getInt(1), b.getInt(2), b.getInt(3));
            button = row.getBoolean(2);
        }
    }

    AccessibleControls(View view) {
        super(view);
        manager = view.getContext().getSystemService(AccessibilityManager.class);
        ViewCompat.setAccessibilityDelegate(view, this);
        view.setOnHoverListener((v, event) -> dispatchHoverEvent(event));
    }

    void start() {
        manager.addAccessibilityStateChangeListener(listener);
        manager.addTouchExplorationStateChangeListener(exploration);
        enable(manager.isEnabled());
    }

    void stop() {
        manager.removeAccessibilityStateChangeListener(listener);
        manager.removeTouchExplorationStateChangeListener(exploration);
    }

    private void explore(boolean ignored) {
        enable(manager.isEnabled());
    }

    private void enable(boolean on) {
        if (!on) controls.clear();
        MainActivity.emit("accessibility", on && manager.isTouchExplorationEnabled() ? "read" : Boolean.toString(on));
    }

    void update(String json) {
        controls.clear();
        try {
            JSONArray rows = new JSONArray(json);
            for (int i = 0; i < rows.length(); ++i) {
                controls.add(new Control(rows.getJSONArray(i)));
            }
        } catch (JSONException invalid) {
            controls.clear();
        }
        invalidateRoot();
    }

    @Override protected int getVirtualViewAt(float x, float y) {
        for (int i = 0; i < controls.size(); i++) {
            if (controls.get(i).bounds.contains((int)x, (int)y)) return i;
        }
        return INVALID_ID;
    }

    @Override protected void getVisibleVirtualViews(List<Integer> ids) {
        for (int i = 0; i < controls.size(); i++) ids.add(i);
    }

    @Override protected void onPopulateNodeForVirtualView(int id, AccessibilityNodeInfoCompat node) {
        // TalkBack may still have focus on a button from the previous panel.
        if (id < 0 || id >= controls.size()) {
            node.setContentDescription("");
            node.setBoundsInParent(new Rect());
            node.setEnabled(false);
            return;
        }
        Control control = controls.get(id);
        node.setBoundsInParent(control.bounds);
        if (!control.button) {
            node.setClassName(android.widget.TextView.class.getName());
            node.setText(control.name);
            return;
        }
        node.setClassName(Button.class.getName());
        node.setContentDescription(control.name);
        node.setClickable(true);
        node.addAction(AccessibilityNodeInfoCompat.ACTION_CLICK);
    }

    @Override protected boolean onPerformActionForVirtualView(int id, int action, Bundle args) {
        if (action != AccessibilityNodeInfoCompat.ACTION_CLICK || id < 0 || id >= controls.size()) {
            return false;
        }
        if (!controls.get(id).button) return false;
        MainActivity.emit("action", id + "/" + controls.get(id).name);
        sendEventForVirtualView(id, AccessibilityEvent.TYPE_VIEW_CLICKED);
        return true;
    }

    @Override protected void onPopulateNodeForHost(AccessibilityNodeInfoCompat node) {
        node.setContentDescription("Notum");
        node.setScrollable(true);
        node.addAction(AccessibilityNodeInfoCompat.ACTION_SCROLL_FORWARD);
        node.addAction(AccessibilityNodeInfoCompat.ACTION_SCROLL_BACKWARD);
    }

    @Override public boolean performAccessibilityAction(View host, int action, Bundle args) {
        if (action == AccessibilityNodeInfoCompat.ACTION_SCROLL_FORWARD ||
                action == AccessibilityNodeInfoCompat.ACTION_SCROLL_BACKWARD) {
            MainActivity.emit("action", action == AccessibilityNodeInfoCompat.ACTION_SCROLL_FORWARD ?
                    "forward" : "backward");
            return true;
        }
        return super.performAccessibilityAction(host, action, args);
    }
}
