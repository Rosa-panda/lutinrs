package dev.lutinrs.consumerdriver;

import android.app.Activity;
import android.app.Instrumentation;
import android.app.UiAutomation;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;
import android.os.SystemClock;
import android.util.Base64;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;

/** Validation APK only. Neither code nor signing of the consumer APK changes. */
public final class ConsumerLaunchDriver extends Instrumentation {
    private static final String PACKAGE = "dev.example.consumer.direct";
    private static final String COMPONENT = PACKAGE + "/android.app.NativeActivity";
    private static final String LAUNCHER =
        " -a android.intent.action.MAIN -c android.intent.category.LAUNCHER";
    private static final int LOG_LIMIT = 12 * 1024;

    @Override public void onCreate(Bundle arguments) {
        super.onCreate(arguments);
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

    private static String coldStart(UiAutomation a, Bundle evidence, int index) throws IOException {
        text(a, "am force-stop " + PACKAGE);
        String started = text(a, "am start -W" + LAUNCHER + " -n " + COMPONENT);
        if (!started.matches("(?s).*(?:^|\\n)Status: ok(?:\\r?\\n|$).*")) {
            throw new IOException("independent consumer did not start");
        }
        long deadline = SystemClock.elapsedRealtime() + 8000;
        String pid = null;
        while (SystemClock.elapsedRealtime() < deadline) {
            String observed = text(a, "pidof -s " + PACKAGE);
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
                        || report.contains("Independent consumer hardware RGBA is unsupported"))) {
                    if (!pid.equals(text(a, "pidof -s " + PACKAGE)))
                        throw new IOException("consumer exited during log collection");
                    evidence.putString("lutinrs_launch" + index + "_pid", pid);
                    evidence.putString("lutinrs_launch" + index + "_log", Base64.encodeToString(logs, Base64.NO_WRAP));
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
            String resolved = text(a, "cmd package resolve-activity --brief" + LAUNCHER + " -p " + PACKAGE);
            String[] lines = resolved.split("\\r?\\n");
            if (!COMPONENT.equals(lines[lines.length - 1]))
                throw new IOException("wrong independent consumer launcher");
            evidence.putString("lutinrs_driver_api", positive(text(a, "getprop ro.build.version.sdk")));
            evidence.putString("lutinrs_driver_page", positive(text(a, "getconf PAGE_SIZE")));
            String abi = text(a, "getprop ro.product.cpu.abi");
            if ("arm64-v8a".equals(abi)) abi = "aarch64";
            if (!"aarch64".equals(abi) && !"x86_64".equals(abi))
                throw new IOException("unsupported test architecture");
            evidence.putString("lutinrs_driver_arch", abi);
            String first = coldStart(a, evidence, 1);
            if (first.equals(coldStart(a, evidence, 2))) throw new IOException("consumer reused a process");
            result = Activity.RESULT_OK;
        } catch (Exception e) {
            evidence.putString("lutinrs_driver_error", e.toString());
        }
        finish(result, evidence);
    }
}
