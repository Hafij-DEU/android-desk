import android.content.Context;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.content.res.Resources;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.drawable.Drawable;
import android.os.Looper;
import android.util.DisplayMetrics;

import java.io.ByteArrayOutputStream;
import java.io.DataOutputStream;
import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;

/**
 * Tiny shell-side helper run via `adb shell CLASSPATH=... app_process / IconDumper <pkg...>`.
 * Renders genuine Android app launcher icons (including AdaptiveIconDrawable, VectorDrawable,
 * and split-APK resources) into 72x72 PNGs and writes framed binary records to stdout.
 */
public final class IconDumper {
    private static final int ICON_SIZE = 72;

    private static Drawable loadIcon(Context sysCtx, PackageManager pm, String pkg) {
        ApplicationInfo ai = null;
        try {
            ai = pm.getApplicationInfo(pkg, 0);
        } catch (Throwable ignored) {
        }

        // 1. Best path: createPackageContext loads base + all split APKs with full theme support.
        if (ai != null && ai.icon != 0) {
            try {
                Context pkgCtx = sysCtx.createPackageContext(pkg, Context.CONTEXT_IGNORE_SECURITY);
                Resources res = pkgCtx.getResources();
                Drawable d = res.getDrawableForDensity(ai.icon, DisplayMetrics.DENSITY_XXHIGH, pkgCtx.getTheme());
                if (d != null) return d;
                d = res.getDrawable(ai.icon, pkgCtx.getTheme());
                if (d != null) return d;
            } catch (Throwable ignored) {
            }

            // 2. Fallback: PackageManager.getResourcesForApplication
            try {
                Resources res = pm.getResourcesForApplication(ai);
                Drawable d = res.getDrawableForDensity(ai.icon, DisplayMetrics.DENSITY_XXHIGH, null);
                if (d != null) return d;
                d = res.getDrawable(ai.icon, null);
                if (d != null) return d;
            } catch (Throwable ignored) {
            }
        }

        // 3. Last resort: PackageManager.getApplicationIcon (may return default Android icon on some ROMs)
        try {
            return pm.getApplicationIcon(pkg);
        } catch (Throwable ignored) {
            return null;
        }
    }

    public static void main(String[] args) {
        if (args == null || args.length == 0) {
            return;
        }
        try {
            if (Looper.getMainLooper() == null) {
                Looper.prepareMainLooper();
            }
            Class<?> atClass = Class.forName("android.app.ActivityThread");
            Method systemMain = atClass.getMethod("systemMain");
            Object at = systemMain.invoke(null);
            Method getSysCtx = atClass.getMethod("getSystemContext");
            Context ctx = (Context) getSysCtx.invoke(at);
            PackageManager pm = ctx.getPackageManager();

            DataOutputStream out = new DataOutputStream(new FileOutputStream(FileDescriptor.out));
            out.writeBytes("ADICONS1");

            Bitmap bmp = Bitmap.createBitmap(ICON_SIZE, ICON_SIZE, Bitmap.Config.ARGB_8888);
            Canvas canvas = new Canvas(bmp);
            ByteArrayOutputStream pngBuf = new ByteArrayOutputStream(8192);

            for (String pkg : args) {
                if (pkg == null || pkg.isEmpty()) {
                    continue;
                }
                try {
                    Drawable d = loadIcon(ctx, pm, pkg);
                    if (d == null) {
                        continue;
                    }
                    bmp.eraseColor(0);
                    d.setBounds(0, 0, ICON_SIZE, ICON_SIZE);
                    d.draw(canvas);
                    pngBuf.reset();
                    if (bmp.compress(Bitmap.CompressFormat.PNG, 90, pngBuf)) {
                        byte[] pkgBytes = pkg.getBytes(StandardCharsets.UTF_8);
                        byte[] pngBytes = pngBuf.toByteArray();
                        if (pkgBytes.length <= 512 && pngBytes.length > 0 && pngBytes.length <= 262144) {
                            out.writeShort(pkgBytes.length);
                            out.write(pkgBytes);
                            out.writeInt(pngBytes.length);
                            out.write(pngBytes);
                        }
                    }
                } catch (Throwable ignored) {
                }
            }
            out.writeShort(0);
            out.flush();
        } catch (Throwable t) {
            System.err.println("IconDumper error: " + t);
            System.exit(1);
        }
    }
}
