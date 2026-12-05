package com.androiddesk.companion;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.media.projection.MediaProjectionManager;
import android.net.wifi.WifiInfo;
import android.net.wifi.WifiManager;
import android.os.BatteryManager;
import android.os.Build;
import android.os.Bundle;
import android.provider.Settings;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import android.widget.Toast;

import java.net.Inet4Address;
import java.net.InetAddress;
import java.net.NetworkInterface;
import java.util.Collections;

public class MainActivity extends Activity {
    private static final int REQ_MEDIA_PROJECTION = 4001;

    private TextView statusBadge;
    private TextView touchBadge;
    private TextView infoView;
    private TextView mirrorBtn;
    private TextView serviceBtn;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);

        ScrollView scroll = new ScrollView(this);
        scroll.setBackgroundColor(Color.parseColor("#0B1120"));
        scroll.setFillViewport(true);

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setPadding(dp(20), dp(48), dp(20), dp(32));
        scroll.addView(root);

        // Header
        TextView title = new TextView(this);
        title.setText("Android Desk Companion");
        title.setTextColor(Color.WHITE);
        title.setTextSize(TypedValue.COMPLEX_UNIT_SP, 24);
        title.setTypeface(Typeface.DEFAULT_BOLD);
        root.addView(title);

        TextView sub = new TextView(this);
        sub.setText("No-Debugging Wi-Fi Mirror & Remote Touch + Wireless ADB Helper");
        sub.setTextColor(Color.parseColor("#94A3B8"));
        sub.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13.5f);
        sub.setPadding(0, dp(4), 0, dp(18));
        root.addView(sub);

        // No-Debugging Wi-Fi Mirror Card
        LinearLayout mirrorCard = makeCard();
        root.addView(mirrorCard);

        statusBadge = new TextView(this);
        statusBadge.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13.5f);
        statusBadge.setTypeface(Typeface.DEFAULT_BOLD);
        mirrorCard.addView(statusBadge);

        touchBadge = new TextView(this);
        touchBadge.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f);
        touchBadge.setPadding(0, dp(4), 0, 0);
        mirrorCard.addView(touchBadge);

        infoView = new TextView(this);
        infoView.setTextColor(Color.parseColor("#E2E8F0"));
        infoView.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13.5f);
        infoView.setLineSpacing(dp(4), 1.0f);
        infoView.setPadding(0, dp(10), 0, dp(14));
        mirrorCard.addView(infoView);

        mirrorBtn = makeButton("Start Wi-Fi Mirror (No Debugging)", "#2563EB", Color.WHITE);
        mirrorBtn.setOnClickListener(v -> toggleMirror());
        mirrorCard.addView(mirrorBtn);

        addSpacer(mirrorCard, 10);

        TextView touchBtn = makeButton("Enable Remote Touch (Accessibility)", "#1E293B", Color.WHITE);
        touchBtn.setOnClickListener(v -> openSettingsSafe(Settings.ACTION_ACCESSIBILITY_SETTINGS));
        mirrorCard.addView(touchBtn);

        addSpacer(root, 14);

        // Quick Actions Card
        LinearLayout actions = makeCard();
        root.addView(actions);

        TextView actTitle = new TextView(this);
        actTitle.setText("Quick Setup & Tools");
        actTitle.setTextColor(Color.WHITE);
        actTitle.setTextSize(TypedValue.COMPLEX_UNIT_SP, 16);
        actTitle.setTypeface(Typeface.DEFAULT_BOLD);
        actTitle.setPadding(0, 0, 0, dp(12));
        actions.addView(actTitle);

        TextView copyIpBtn = makeButton("Copy Wi-Fi IP Address", "#1E293B", Color.WHITE);
        copyIpBtn.setOnClickListener(v -> {
            String ip = detectWifiIp();
            ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
            if (cm != null) {
                cm.setPrimaryClip(ClipData.newPlainText("Wi-Fi IP", ip));
                Toast.makeText(this, "Copied: " + ip, Toast.LENGTH_SHORT).show();
            }
        });
        actions.addView(copyIpBtn);
        addSpacer(actions, 10);

        serviceBtn = makeButton("Start Background Bridge", "#1E293B", Color.WHITE);
        serviceBtn.setOnClickListener(v -> toggleBridge());
        actions.addView(serviceBtn);
        addSpacer(actions, 10);

        TextView devBtn = makeButton("Open Developer / Wireless Debugging", "#1E293B", Color.WHITE);
        devBtn.setOnClickListener(v -> openSettingsSafe(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS));
        actions.addView(devBtn);

        setContentView(scroll);

        if (!BridgeService.isRunning()) {
            startBridgeService();
        }
        refreshUi();
    }

    @Override
    protected void onResume() {
        super.onResume();
        refreshUi();
    }

    private void toggleMirror() {
        if (MirrorService.isRunning()) {
            stopService(new Intent(this, MirrorService.class));
            statusBadge.postDelayed(this::refreshUi, 200);
            return;
        }
        MediaProjectionManager mpm =
            (MediaProjectionManager) getSystemService(Context.MEDIA_PROJECTION_SERVICE);
        if (mpm != null) {
            startActivityForResult(mpm.createScreenCaptureIntent(), REQ_MEDIA_PROJECTION);
        }
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode == REQ_MEDIA_PROJECTION) {
            if (resultCode == RESULT_OK && data != null) {
                Intent svc = new Intent(this, MirrorService.class);
                svc.putExtra(MirrorService.EXTRA_RESULT_CODE, resultCode);
                svc.putExtra(MirrorService.EXTRA_RESULT_DATA, data);
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                    startForegroundService(svc);
                } else {
                    startService(svc);
                }
                Toast.makeText(this, "Wi-Fi Mirror started on port " + MirrorService.MIRROR_PORT, Toast.LENGTH_SHORT).show();
            } else {
                Toast.makeText(this, "Screen sharing permission declined", Toast.LENGTH_SHORT).show();
            }
            statusBadge.postDelayed(this::refreshUi, 250);
        }
    }

    private void toggleBridge() {
        if (BridgeService.isRunning()) {
            stopService(new Intent(this, BridgeService.class));
        } else {
            startBridgeService();
        }
        statusBadge.postDelayed(this::refreshUi, 200);
    }

    private void startBridgeService() {
        Intent svc = new Intent(this, BridgeService.class);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            startForegroundService(svc);
        } else {
            startService(svc);
        }
    }

    private void refreshUi() {
        boolean mirrorOn = MirrorService.isRunning();
        boolean touchOn = TouchControlService.isConnected();
        boolean bridgeOn = BridgeService.isRunning();
        String ip = detectWifiIp();

        statusBadge.setText(mirrorOn
            ? "● Wi-Fi Mirror LIVE (" + ip + ":" + MirrorService.MIRROR_PORT + ")"
            : "○ Wi-Fi Mirror Stopped");
        statusBadge.setTextColor(Color.parseColor(mirrorOn ? "#34D399" : "#94A3B8"));
        mirrorBtn.setText(mirrorOn ? "Stop Wi-Fi Mirror" : "Start Wi-Fi Mirror (No Debugging)");

        touchBadge.setText(touchOn
            ? "● Remote Touch Control Ready"
            : "○ Remote Touch Off (Enable in Accessibility for mouse clicks)");
        touchBadge.setTextColor(Color.parseColor(touchOn ? "#60A5FA" : "#F59E0B"));

        serviceBtn.setText(bridgeOn ? "Stop Background Bridge" : "Start Background Bridge");

        int batt = getBatteryPercent();
        infoView.setText(
            "Device: " + Build.MANUFACTURER + " " + Build.MODEL + "\n" +
            "Android: " + Build.VERSION.RELEASE + " (API " + Build.VERSION.SDK_INT + ")\n" +
            "Wi-Fi IP: " + ip + "  ·  Battery: " + batt + "%"
        );
    }

    private void openSettingsSafe(String action) {
        try {
            startActivity(new Intent(action));
        } catch (Exception e) {
            try {
                startActivity(new Intent(Settings.ACTION_SETTINGS));
            } catch (Exception ignored) {
            }
        }
    }

    private int getBatteryPercent() {
        Intent b = registerReceiver(null, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
        if (b == null) return -1;
        int level = b.getIntExtra(BatteryManager.EXTRA_LEVEL, -1);
        int scale = b.getIntExtra(BatteryManager.EXTRA_SCALE, 100);
        return scale > 0 ? (level * 100) / scale : level;
    }

    private String detectWifiIp() {
        try {
            for (NetworkInterface nif : Collections.list(NetworkInterface.getNetworkInterfaces())) {
                if (!nif.isUp() || nif.isLoopback()) continue;
                for (InetAddress addr : Collections.list(nif.getInetAddresses())) {
                    if (addr instanceof Inet4Address && !addr.isLoopbackAddress()) {
                        return addr.getHostAddress();
                    }
                }
            }
        } catch (Exception ignored) {
        }
        try {
            WifiManager wm = (WifiManager) getApplicationContext().getSystemService(Context.WIFI_SERVICE);
            if (wm != null) {
                WifiInfo wi = wm.getConnectionInfo();
                int ip = wi.getIpAddress();
                if (ip != 0) {
                    return (ip & 0xff) + "." + ((ip >> 8) & 0xff) + "." + ((ip >> 16) & 0xff) + "." + ((ip >> 24) & 0xff);
                }
            }
        } catch (Exception ignored) {
        }
        return "Not connected";
    }

    private LinearLayout makeCard() {
        LinearLayout card = new LinearLayout(this);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setPadding(dp(18), dp(18), dp(18), dp(18));
        GradientDrawable bg = new GradientDrawable();
        bg.setColor(Color.parseColor("#111827"));
        bg.setCornerRadius(dp(18));
        bg.setStroke(dp(1), Color.parseColor("#1F2937"));
        card.setBackground(bg);
        return card;
    }

    private TextView makeButton(String label, String hexBg, int textColor) {
        TextView btn = new TextView(this);
        btn.setText(label);
        btn.setTextColor(textColor);
        btn.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14.5f);
        btn.setTypeface(Typeface.DEFAULT_BOLD);
        btn.setGravity(Gravity.CENTER);
        btn.setPadding(dp(16), dp(13), dp(16), dp(13));
        GradientDrawable bg = new GradientDrawable();
        bg.setColor(Color.parseColor(hexBg));
        bg.setCornerRadius(dp(14));
        btn.setBackground(bg);
        return btn;
    }

    private void addSpacer(LinearLayout parent, int heightDp) {
        View v = new View(this);
        parent.addView(v, new LinearLayout.LayoutParams(1, dp(heightDp)));
    }

    private int dp(int v) {
        return Math.round(v * getResources().getDisplayMetrics().density);
    }
}
