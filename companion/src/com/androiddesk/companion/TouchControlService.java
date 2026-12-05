package com.androiddesk.companion;

import android.accessibilityservice.AccessibilityService;
import android.accessibilityservice.GestureDescription;
import android.graphics.Path;
import android.view.accessibility.AccessibilityEvent;

public class TouchControlService extends AccessibilityService {
    private static volatile TouchControlService instance;

    public static boolean isConnected() {
        return instance != null;
    }

    public static void performTap(float normX, float normY) {
        TouchControlService svc = instance;
        if (svc == null) return;
        int sw = svc.getResources().getDisplayMetrics().widthPixels;
        int sh = svc.getResources().getDisplayMetrics().heightPixels;
        float px = clamp(normX, 0f, 1f) * sw;
        float py = clamp(normY, 0f, 1f) * sh;
        Path path = new Path();
        path.moveTo(px, py);
        GestureDescription.StrokeDescription stroke =
            new GestureDescription.StrokeDescription(path, 0, 50);
        svc.dispatchGesture(new GestureDescription.Builder().addStroke(stroke).build(), null, null);
    }

    public static void performSwipe(float nx1, float ny1, float nx2, float ny2, int durationMs) {
        TouchControlService svc = instance;
        if (svc == null) return;
        int sw = svc.getResources().getDisplayMetrics().widthPixels;
        int sh = svc.getResources().getDisplayMetrics().heightPixels;
        float x1 = clamp(nx1, 0f, 1f) * sw;
        float y1 = clamp(ny1, 0f, 1f) * sh;
        float x2 = clamp(nx2, 0f, 1f) * sw;
        float y2 = clamp(ny2, 0f, 1f) * sh;
        Path path = new Path();
        path.moveTo(x1, y1);
        path.lineTo(x2, y2);
        int dur = Math.max(60, Math.min(durationMs, 1500));
        GestureDescription.StrokeDescription stroke =
            new GestureDescription.StrokeDescription(path, 0, dur);
        svc.dispatchGesture(new GestureDescription.Builder().addStroke(stroke).build(), null, null);
    }

    public static void performAction(int code) {
        TouchControlService svc = instance;
        if (svc == null) return;
        switch (code) {
            case 1:
                svc.performGlobalAction(GLOBAL_ACTION_BACK);
                break;
            case 2:
                svc.performGlobalAction(GLOBAL_ACTION_HOME);
                break;
            case 3:
                svc.performGlobalAction(GLOBAL_ACTION_RECENTS);
                break;
            case 4:
                svc.performGlobalAction(GLOBAL_ACTION_NOTIFICATIONS);
                break;
            default:
                break;
        }
    }

    private static float clamp(float v, float lo, float hi) {
        return Math.max(lo, Math.min(hi, v));
    }

    @Override
    protected void onServiceConnected() {
        super.onServiceConnected();
        instance = this;
    }

    @Override
    public void onAccessibilityEvent(AccessibilityEvent event) {
    }

    @Override
    public void onInterrupt() {
    }

    @Override
    public void onDestroy() {
        if (instance == this) instance = null;
        super.onDestroy();
    }
}
