package com.androiddesk.companion;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.media.Ringtone;
import android.media.RingtoneManager;
import android.net.Uri;
import android.os.BatteryManager;
import android.os.Build;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.atomic.AtomicBoolean;

public class BridgeService extends Service {
    public static final int BRIDGE_PORT = 27199;
    private static final String CHANNEL_ID = "android_desk_bridge";
    private static final AtomicBoolean RUNNING = new AtomicBoolean(false);

    private ServerSocket serverSocket;
    private Thread serverThread;
    private final Handler mainHandler = new Handler(Looper.getMainLooper());

    public static boolean isRunning() {
        return RUNNING.get();
    }

    @Override
    public void onCreate() {
        super.onCreate();
        RUNNING.set(true);
        startAsForeground();
        startHttpBridge();
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent != null && "com.androiddesk.companion.PING".equals(intent.getAction())) {
            playPing();
        }
        return START_STICKY;
    }

    @Override
    public void onDestroy() {
        RUNNING.set(false);
        try {
            if (serverSocket != null) serverSocket.close();
        } catch (Exception ignored) {
        }
        super.onDestroy();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }

    private void startAsForeground() {
        NotificationManager nm = (NotificationManager) getSystemService(Context.NOTIFICATION_SERVICE);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && nm != null) {
            NotificationChannel ch = new NotificationChannel(
                CHANNEL_ID,
                "Android Desk Bridge",
                NotificationManager.IMPORTANCE_LOW
            );
            nm.createNotificationChannel(ch);
        }

        Intent openIntent = new Intent(this, MainActivity.class);
        int piFlags = Build.VERSION.SDK_INT >= Build.VERSION_CODES.M
            ? PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT
            : PendingIntent.FLAG_UPDATE_CURRENT;
        PendingIntent pi = PendingIntent.getActivity(this, 0, openIntent, piFlags);

        Notification.Builder nb = Build.VERSION.SDK_INT >= Build.VERSION_CODES.O
            ? new Notification.Builder(this, CHANNEL_ID)
            : new Notification.Builder(this);
        Notification n = nb
            .setContentTitle("Android Desk Connected")
            .setContentText("Desktop companion bridge active on port " + BRIDGE_PORT)
            .setSmallIcon(android.R.drawable.stat_sys_data_bluetooth)
            .setContentIntent(pi)
            .setOngoing(true)
            .build();
        startForeground(1001, n);
    }

    private void startHttpBridge() {
        serverThread = new Thread(() -> {
            try {
                serverSocket = new ServerSocket(BRIDGE_PORT, 8, InetAddress.getByName("127.0.0.1"));
                while (RUNNING.get() && !serverSocket.isClosed()) {
                    Socket client = serverSocket.accept();
                    handleClient(client);
                }
            } catch (Exception ignored) {
            }
        }, "android-desk-bridge");
        serverThread.start();
    }

    private void handleClient(Socket sock) {
        try (Socket s = sock) {
            s.setSoTimeout(3000);
            BufferedReader br = new BufferedReader(new InputStreamReader(s.getInputStream(), StandardCharsets.UTF_8));
            String reqLine = br.readLine();
            if (reqLine == null) return;
            String[] parts = reqLine.split(" ");
            String path = parts.length > 1 ? parts[1] : "/";

            String body;
            if (path.startsWith("/ping")) {
                playPing();
                body = "{\"ok\":true,\"action\":\"ping\"}";
            } else if (path.startsWith("/clipboard")) {
                String clip = readClipboard();
                body = "{\"ok\":true,\"clipboard\":\"" + escapeJson(clip) + "\"}";
            } else {
                body = "{\"ok\":true,\"model\":\"" + escapeJson(Build.MODEL)
                    + "\",\"android\":\"" + escapeJson(Build.VERSION.RELEASE)
                    + "\",\"battery\":" + getBatteryPercent() + "}";
            }

            byte[] bytes = body.getBytes(StandardCharsets.UTF_8);
            String hdr = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: "
                + bytes.length + "\r\nConnection: close\r\n\r\n";
            OutputStream out = s.getOutputStream();
            out.write(hdr.getBytes(StandardCharsets.UTF_8));
            out.write(bytes);
            out.flush();
        } catch (Exception ignored) {
        }
    }

    private void playPing() {
        mainHandler.post(() -> {
            try {
                Uri uri = RingtoneManager.getDefaultUri(RingtoneManager.TYPE_NOTIFICATION);
                Ringtone r = RingtoneManager.getRingtone(getApplicationContext(), uri);
                if (r != null) r.play();
            } catch (Exception ignored) {
            }
        });
    }

    private String readClipboard() {
        final String[] holder = {""};
        try {
            ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
            if (cm != null && cm.hasPrimaryClip()) {
                ClipData cd = cm.getPrimaryClip();
                if (cd != null && cd.getItemCount() > 0 && cd.getItemAt(0).getText() != null) {
                    holder[0] = cd.getItemAt(0).getText().toString();
                }
            }
        } catch (Exception ignored) {
        }
        return holder[0];
    }

    private int getBatteryPercent() {
        Intent b = registerReceiver(null, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
        if (b == null) return -1;
        int level = b.getIntExtra(BatteryManager.EXTRA_LEVEL, -1);
        int scale = b.getIntExtra(BatteryManager.EXTRA_SCALE, 100);
        return scale > 0 ? (level * 100) / scale : level;
    }

    private static String escapeJson(String s) {
        if (s == null) return "";
        return s.replace("\\", "\\\\").replace("\"", "\\\"").replace("\n", "\\n").replace("\r", "");
    }
}
