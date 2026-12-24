package dev.lutinrs.consumerdriver;

import android.app.Activity;
import android.app.Instrumentation;
import android.app.UiAutomation;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;
import android.os.SystemClock;
import android.util.Base64;
import android.view.accessibility.AccessibilityNodeInfo;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;

/** Validation APK only. Neither code nor signing of the consumer APK changes. */
public final class ConsumerLaunchDriver extends Instrumentation {
    private static final String DIRECT = "dev.example.consumer.direct";
    private static final String VISIBLE = "dev.example.consumer.visible";
    private boolean visibleFrame;
    private static final String LAUNCHER =
        " -a android.intent.action.MAIN -c android.intent.category.LAUNCHER";
    private static final int LOG_LIMIT = 12 * 1024;

    @Override public void onCreate(Bundle arguments) {
        super.onCreate(arguments);
        visibleFrame = arguments != null && "1".equals(arguments.getString("visible_frame"));
        start();
    }

    private static byte[] shell(UiAutomation automation, String command) throws IOException {
        ParcelFileDescriptor fd = automation.executeShellCommand(command);
        if (fd == null) throw new IOException("test shell unavailable");
        try (InputStream in = new ParcelFileDescriptor.AutoCloseInputStream(fd);
             ByteArrayOutputStream out = new ByteArrayOutputStream()) {
            byte[] chunk = new byte[1024];
            for (int n; (n = in.read(chunk)) != -1;) {
                if (n > LOG_LIMIT - out.size()) throw new IOException("test output exceeded its bound");
                out.write(chunk, 0, n);
            }
            return out.toByteArray();
        }
    }

    private static String text(UiAutomation automation, String command) throws IOException {
        return new String(shell(automation, command), StandardCharsets.UTF_8).trim();
    }

    private static String positive(String value) throws IOException {
        if (!value.matches("[1-9][0-9]{0,8}")) throw new IOException("missing numeric device evidence");
        return value;
    }

    private static boolean nearColor(int actual, int expected) {
        return Math.abs(Color.red(actual) - Color.red(expected)) <= 6
            && Math.abs(Color.green(actual) - Color.green(expected)) <= 6
            && Math.abs(Color.blue(actual) - Color.blue(expected)) <= 6;
    }

    // Disposable emulator only. Observe the fixture in the foreground, then
    // discard the bitmap. Neither screen bytes nor screenshots leave the device.
    private static boolean seesPattern(UiAutomation a, String target) {
        AccessibilityNodeInfo root = a.getRootInActiveWindow();
        if (root == null || root.getPackageName() == null || !target.contentEquals(root.getPackageName())) {
            return false;
        }
        Bitmap bitmap = a.takeScreenshot();
        if (bitmap == null) return false;
        try {
            int w = bitmap.getWidth(), h = bitmap.getHeight();
            int dark = Color.rgb(0x19, 0x26, 0x38), amber = Color.rgb(0xfb, 0xb9, 0x5c);
            return w >= 60 && h >= 60
                && nearColor(bitmap.getPixel(w / 6, h / 2), dark)
                && nearColor(bitmap.getPixel(w / 2, h / 2), amber)
                && nearColor(bitmap.getPixel(w - w / 6 - 1, h / 2), dark);
        } finally {
            bitmap.recycle();
        }
    }

    private String coldStart(UiAutomation a, Bundle evidence, int index, String target, String component)
            throws IOException {
        text(a, "am force-stop " + target);
        String started = text(a, "am start -W" + LAUNCHER + " -n " + component);
        if (!started.matches("(?s).*(?:^|\\n)Status: ok(?:\\r?\\n|$).*")) {
            throw new IOException("independent consumer did not start");
        }
        long deadline = SystemClock.elapsedRealtime() + 8000;
        String pid = null;
        while (SystemClock.elapsedRealtime() < deadline) {
            String observed = text(a, "pidof -s " + target);
            if (!observed.isEmpty()) {
                observed = positive(observed);
                if (pid != null && !pid.equals(observed))
                    throw new IOException("consumer restarted during one launch");
                pid = observed;
                byte[] logs = shell(a, "logcat -d -v threadtime --pid=" + pid
                    + " -s lutinrs-demo:I AndroidRuntime:E libc:F");
                String report = new String(logs, StandardCharsets.UTF_8);
                if (report.contains("Android delivered Runnable.run() to Rust")
                    && report.contains("Independent consumer verified limited BT.709 RGBA")
                    && (report.contains("Independent consumer verified hardware RGBA equivalence")
                        || report.contains("Independent consumer hardware RGBA is unsupported"))
                    && (!visibleFrame || (report.contains("Native first-frame submitted surface=Created")
                        && seesPattern(a, target)))) {
                    if (!pid.equals(text(a, "pidof -s " + target)))
                        throw new IOException("consumer exited during log collection");
                    evidence.putString("lutinrs_launch" + index + "_pid", pid);
                    evidence.putString("lutinrs_launch" + index + "_log", Base64.encodeToString(logs, Base64.NO_WRAP));
                    if (visibleFrame) evidence.putString("lutinrs_launch" + index + "_visible", "app-owned stripe observed");
                    return pid;
                }
            } else if (pid != null) {
                throw new IOException("consumer exited before both worker markers");
            }
            SystemClock.sleep(150);
        }
        throw new IOException("independent consumer did not emit complete acceptance evidence");
    }

    @Override public void onStart() {
        Bundle evidence = new Bundle();
        int result = Activity.RESULT_CANCELED;
        try {
            UiAutomation a = getUiAutomation();
            if (a == null) throw new IOException("test automation unavailable");
            if (visibleFrame && !"1".equals(text(a, "getprop ro.kernel.qemu")))
                throw new IOException("visible comparison is restricted to the disposable emulator");
            String target = visibleFrame ? VISIBLE : DIRECT;
            String component = target + "/android.app.NativeActivity";
            String resolved = text(a, "cmd package resolve-activity --brief" + LAUNCHER + " -p " + target);
            String[] lines = resolved.split("\\r?\\n");
            if (!component.equals(lines[lines.length - 1]))
                throw new IOException("wrong independent consumer launcher");
            evidence.putString("lutinrs_driver_api", positive(text(a, "getprop ro.build.version.sdk")));
            evidence.putString("lutinrs_driver_page", positive(text(a, "getconf PAGE_SIZE")));
            String abi = text(a, "getprop ro.product.cpu.abi");
            if ("arm64-v8a".equals(abi)) abi = "aarch64";
            if (!"aarch64".equals(abi) && !"x86_64".equals(abi))
                throw new IOException("unsupported test architecture");
            evidence.putString("lutinrs_driver_arch", abi);
            String first = coldStart(a, evidence, 1, target, component);
            if (first.equals(coldStart(a, evidence, 2, target, component))) throw new IOException("consumer reused a process");
            result = Activity.RESULT_OK;
        } catch (Exception e) {
            evidence.putString("lutinrs_driver_error", e.toString());
        }
        finish(result, evidence);
    }
}
