package com.androiddesk.companion;

import android.app.Activity;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.graphics.Bitmap;
import android.graphics.PixelFormat;
import android.hardware.display.DisplayManager;
import android.hardware.display.VirtualDisplay;
import android.media.Image;
import android.media.ImageReader;
import android.media.projection.MediaProjection;
import android.media.projection.MediaProjectionManager;
import android.os.Build;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.IBinder;
import android.util.DisplayMetrics;
import android.view.WindowManager;

import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.net.ServerSocket;
import java.net.Socket;
import java.nio.ByteBuffer;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicReference;

public class MirrorService extends Service {
    public static final int MIRROR_PORT = 27200;
    public static final String EXTRA_RESULT_CODE = "result_code";
    public static final String EXTRA_RESULT_DATA = "result_data";
    private static final String CHANNEL_ID = "android_desk_mirror";

    private static final AtomicBoolean RUNNING = new AtomicBoolean(false);
    private MediaProjection mediaProjection;
    private VirtualDisplay virtualDisplay;
    private ImageReader imageReader;
    private HandlerThread captureThread;
    private Handler captureHandler;
    private ServerSocket serverSocket;
    private final AtomicReference<byte[]> latestJpeg = new AtomicReference<>(null);
    private volatile int frameW = 0;
    private volatile int frameH = 0;
    private volatile long lastCaptureMs = 0;

    public static boolean isRunning() {
        return RUNNING.get();
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent == null) {
            stopSelf();
            return START_NOT_STICKY;
        }
        int resultCode = intent.getIntExtra(EXTRA_RESULT_CODE, Activity.RESULT_CANCELED);
        Intent resultData = intent.getParcelableExtra(EXTRA_RESULT_DATA);
        if (resultCode != Activity.RESULT_OK || resultData == null) {
            stopSelf();
            return START_NOT_STICKY;
        }

        startAsForeground();
        RUNNING.set(true);
        startProjection(resultCode, resultData);
        startTcpServer();
        return START_NOT_STICKY;
    }

    private void startAsForeground() {
        NotificationManager nm = (NotificationManager) getSystemService(Context.NOTIFICATION_SERVICE);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && nm != null) {
            NotificationChannel ch = new NotificationChannel(
                CHANNEL_ID,
                "Android Desk Wi-Fi Mirror",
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
            .setContentTitle("Android Desk Wi-Fi Mirror Active")
            .setContentText("Streaming over Wi-Fi on port " + MIRROR_PORT + " (No Debugging)")
            .setSmallIcon(android.R.drawable.stat_sys_data_bluetooth)
            .setContentIntent(pi)
            .setOngoing(true)
            .build();

        if (Build.VERSION.SDK_INT >= 29) {
            startForeground(1002, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION);
        } else {
            startForeground(1002, n);
        }
    }

    private void startProjection(int resultCode, Intent resultData) {
        MediaProjectionManager mpm =
            (MediaProjectionManager) getSystemService(Context.MEDIA_PROJECTION_SERVICE);
        if (mpm == null) {
            stopSelf();
            return;
        }
        mediaProjection = mpm.getMediaProjection(resultCode, resultData);
        if (mediaProjection == null) {
            stopSelf();
            return;
        }

        DisplayMetrics dm = new DisplayMetrics();
        WindowManager wm = (WindowManager) getSystemService(Context.WINDOW_SERVICE);
        if (wm != null && wm.getDefaultDisplay() != null) {
            wm.getDefaultDisplay().getRealMetrics(dm);
        } else {
            dm = getResources().getDisplayMetrics();
        }

        // Scale down to max 720px on the longer side for fast low-latency Wi-Fi streaming
        float scale = 720f / Math.max(dm.widthPixels, dm.heightPixels);
        if (scale > 1f) scale = 1f;
        frameW = Math.max(240, (Math.round(dm.widthPixels * scale) / 2) * 2);
        frameH = Math.max(240, (Math.round(dm.heightPixels * scale) / 2) * 2);

        captureThread = new HandlerThread("android-desk-capture");
        captureThread.start();
        captureHandler = new Handler(captureThread.getLooper());

        imageReader = ImageReader.newInstance(frameW, frameH, PixelFormat.RGBA_8888, 2);
        imageReader.setOnImageAvailableListener(reader -> {
            long now = System.currentTimeMillis();
            Image img = reader.acquireLatestImage();
            if (img == null) return;
            try {
                // Cap at ~22 FPS to keep Wi-Fi smooth and phone cool
                if (now - lastCaptureMs < 45) return;
                lastCaptureMs = now;
                Image.Plane plane = img.getPlanes()[0];
                ByteBuffer buf = plane.getBuffer();
                int pixelStride = plane.getPixelStride();
                int rowStride = plane.getRowStride();
                int rowPadding = rowStride - pixelStride * frameW;

                Bitmap full = Bitmap.createBitmap(
                    frameW + rowPadding / pixelStride,
                    frameH,
                    Bitmap.Config.ARGB_8888
                );
                full.copyPixelsFromBuffer(buf);
                Bitmap cropped = (rowPadding == 0)
                    ? full
                    : Bitmap.createBitmap(full, 0, 0, frameW, frameH);
                if (cropped != full) full.recycle();

                ByteArrayOutputStream baos = new ByteArrayOutputStream(32768);
                cropped.compress(Bitmap.CompressFormat.JPEG, 68, baos);
                cropped.recycle();
                latestJpeg.set(baos.toByteArray());
            } catch (Exception ignored) {
            } finally {
                img.close();
            }
        }, captureHandler);

        mediaProjection.registerCallback(new MediaProjection.Callback() {
            @Override
            public void onStop() {
                stopSelf();
            }
        }, captureHandler);

        virtualDisplay = mediaProjection.createVirtualDisplay(
            "AndroidDeskMirror",
            frameW,
            frameH,
            dm.densityDpi,
            DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,
            imageReader.getSurface(),
            null,
            captureHandler
        );
    }

    private void startTcpServer() {
        new Thread(() -> {
            try {
                serverSocket = new ServerSocket(MIRROR_PORT);
                while (RUNNING.get() && !serverSocket.isClosed()) {
                    Socket client = serverSocket.accept();
                    handleClient(client);
                }
            } catch (Exception ignored) {
            }
        }, "android-desk-mirror-tcp").start();
    }

    private void handleClient(Socket sock) {
        new Thread(() -> {
            try (Socket s = sock) {
                s.setTcpNoDelay(true);
                DataOutputStream dos = new DataOutputStream(s.getOutputStream());
                DataInputStream dis = new DataInputStream(s.getInputStream());

                // Reader thread for incoming PC touch / swipe / nav control events
                Thread ctrlThread = new Thread(() -> {
                    try {
                        while (RUNNING.get() && !s.isClosed()) {
                            int cmd = dis.readUnsignedByte();
                            if (cmd == 0x10) {
                                int x = dis.readUnsignedShort();
                                int y = dis.readUnsignedShort();
                                int w = Math.max(1, dis.readUnsignedShort());
                                int h = Math.max(1, dis.readUnsignedShort());
                                TouchControlService.performTap((float) x / w, (float) y / h);
                            } else if (cmd == 0x11) {
                                int x1 = dis.readUnsignedShort();
                                int y1 = dis.readUnsignedShort();
                                int x2 = dis.readUnsignedShort();
                                int y2 = dis.readUnsignedShort();
                                int w = Math.max(1, dis.readUnsignedShort());
                                int h = Math.max(1, dis.readUnsignedShort());
                                int dur = dis.readUnsignedShort();
                                TouchControlService.performSwipe(
                                    (float) x1 / w, (float) y1 / h,
                                    (float) x2 / w, (float) y2 / h,
                                    dur
                                );
                            } else if (cmd == 0x12) {
                                int action = dis.readUnsignedByte();
                                TouchControlService.performAction(action);
                            } else {
                                break;
                            }
                        }
                    } catch (Exception ignored) {
                    }
                }, "android-desk-mirror-ctrl");
                ctrlThread.start();

                byte[] lastSent = null;
                long lastHeartbeat = 0;
                while (RUNNING.get() && !s.isClosed()) {
                    byte[] jpeg = latestJpeg.get();
                    long now = System.currentTimeMillis();
                    if (jpeg != null && (jpeg != lastSent || now - lastHeartbeat > 1000)) {
                        dos.writeByte(0x01);
                        dos.writeShort(frameW);
                        dos.writeShort(frameH);
                        dos.writeInt(jpeg.length);
                        dos.write(jpeg);
                        dos.flush();
                        lastSent = jpeg;
                        lastHeartbeat = now;
                    }
                    Thread.sleep(30);
                }
            } catch (Exception ignored) {
            }
        }, "android-desk-mirror-client").start();
    }

    @Override
    public void onDestroy() {
        RUNNING.set(false);
        try {
            if (serverSocket != null) serverSocket.close();
        } catch (Exception ignored) {
        }
        try {
            if (virtualDisplay != null) virtualDisplay.release();
        } catch (Exception ignored) {
        }
        try {
            if (imageReader != null) imageReader.close();
        } catch (Exception ignored) {
        }
        try {
            if (mediaProjection != null) mediaProjection.stop();
        } catch (Exception ignored) {
        }
        if (captureThread != null) {
            captureThread.quitSafely();
        }
        super.onDestroy();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
