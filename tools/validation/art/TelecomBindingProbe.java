package dev.lutinrs.runnable;

import android.app.Activity;
import android.app.ActivityManager;
import android.app.job.JobInfo;
import android.app.job.JobParameters;
import android.app.job.JobScheduler;
import android.app.job.JobService;
import android.app.usage.UsageStatsManager;
import android.app.Application;
import android.app.Instrumentation;
import android.app.NotificationChannel;
import android.app.NotificationChannelGroup;
import android.app.NotificationManager;
import android.app.role.RoleManager;
import android.content.pm.PackageManager;
import android.content.Context;
import android.content.ContextWrapper;
import android.os.UserManager;
import android.os.VibrationEffect;
import android.os.Vibrator;
import android.os.VibratorManager;
import android.content.Intent;
import android.content.IntentFilter;
import android.os.BatteryManager;
import android.content.ComponentName;
import android.content.ServiceConnection;
import android.content.res.Configuration;
import android.media.AudioManager;
import android.graphics.Insets;
import android.hardware.Sensor;
import android.hardware.SensorManager;
import android.hardware.SensorDirectChannel;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsAnimation;
import android.view.animation.OvershootInterpolator;
import android.os.LocaleList;
import android.os.Build;
import android.os.Bundle;
import android.os.IBinder;
import android.os.SystemClock;
import android.util.Log;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;

/** Read-only Telecom preflight plus an isolated, same-app private service round trip. */
public final class TelecomBindingProbe extends Instrumentation {
    private static native int checkProtectedBinding(Context context);
    private static native int checkDirectBoot(Object context);
    private static native int verifyBootPreferenceNamespaces(Context context);
    private static native Context makeDeviceProtectedContext(Object context);
    private static native int checkThreadScheduling(int sdkNice);
    private static native int checkNativeThreadLabel();
    private static native int checkOwnRunQueue();
    private static native long nativeHeapCounter(int field);
    private static native int checkOwnResidentEstimate();
    private static native int checkProcessApplication(Object context, Object expected, int scenario);
    private static native int checkWeakApplication(Context context, Application expected);
    private static native int checkMotionPreflight(Context context, boolean gyro, int selection,
        int max, int reserved, int minimumMicroseconds, float resolution, int reporting,
        boolean wake, int highestDirectRate, boolean shared, boolean hardware);
    private static native int checkHapticDurations(Object vibrator, int a, int b, int c, int d);
    private static native int checkJobReason(Object scheduler, int jobId, int expected);
    private static native int checkHapticSupport(Object vibrator, Object wrong,
                                                  int a, int b, int c, int d, int e);
    private static native int checkBatterySnapshot(Context context, int level, int scale,
                                                   int status, int plugged);
    private static native long decodeWindowInsets(Object insetEvent);
    private static native int checkBackgroundPolicy(Context context, Object wrong, boolean restricted,
                                                     int standbyBucket);
    private static native long decodeWindowGestureInsets(Object insetEvent);
    private static native int checkWindowInsetsAnimation(Object value, int types, long durationMs,
                                                         float fraction, float interpolated);
    private static native int beginPrivateService(Context context, ServiceConnection connection);
    private static native int recordPrivateService(ServiceConnection connection, ComponentName name,
                                                   IBinder binder, int event);
    private static native int finishPrivateService(ServiceConnection connection, ComponentName name,
                                                   IBinder binder, boolean requireConnected);
    private static native int generatedPrivateServiceStep(Context context, ClassLoader parent, int step, int serviceKind);
    private static native int trimStep(Context context, ClassLoader parent, int phase);
    private static native int checkAudioOutputSnapshot(Context context);
    private static native int checkAudioOutputHints(Context context, int rate, int frames);
    private static native int checkAppFdBatch();
    private static native int checkAppFdBatchCancellation();
    private static native int checkNativeFenceCancellation();
    private static native int checkCancellableStage(Context context);
    private static native int checkPhaseAlignedTimer();
    private static native int checkWallClockTimer();
    private static native int checkPhaseTimerCancellation();
    private static native int checkPipeOccupancy();
    private static native int checkPipeCapacityRequest();
    private static native int checkPublishedSparseFile(Context context);
    private static native int checkStagedClear(Context context);
    private static native int checkImageSourceHeader();
    private static native int checkImageSourceReuse();
    private static native int checkCodecConfigLength(Context context);
    private static native int checkSparseStageCopy(Context context);
    private static native int checkAvcTrackDuration(Context context);
    private static native int checkOwnDialerRole(Context context, Object wrong, int expected);
    private static native int checkDeviceTelecomFeatures(Context context, Object wrong, int expected);
    private static native int checkAvcTrackColor(Context context);
    private static native int checkDecodedCodecSdr(Context context);
    private static native int checkFullRangeYuvSdr();
    private static native int checkFullRangeP010();
    private static native int checkNativeNotificationChannel(Context context, boolean present,
                                                            int importance, boolean appEnabled);
    private static native int checkNativeNotificationGroup(Context context, boolean present, boolean blocked);
    private static native int checkClockOffsetChange();
    private static native int audioOutputsStep(Context context, ClassLoader parent, int phase);

    private static final class PrivateConnection implements ServiceConnection {
        final CountDownLatch delivered = new CountDownLatch(1);
        volatile int callbackResult = -1;
        ComponentName lastName;
        IBinder lastBinder;

        @Override public void onServiceConnected(ComponentName name, IBinder binder) {
            lastName = name;
            lastBinder = binder;
            callbackResult = recordPrivateService(this, name, binder, 1);
            delivered.countDown();
        }
        @Override public void onServiceDisconnected(ComponentName name) {
            recordPrivateService(this, name, null, 2);
        }
        @Override public void onNullBinding(ComponentName name) {
            callbackResult = recordPrivateService(this, name, null, 3);
            delivered.countDown();
        }
        @Override public void onBindingDied(ComponentName name) {
            callbackResult = recordPrivateService(this, name, null, 4);
            delivered.countDown();
        }
    }

    private static final class BeginOnMain implements Runnable {
        final Context context;
        final PrivateConnection connection;
        int result = -1;

        BeginOnMain(Context context, PrivateConnection connection) {
            this.context = context;
            this.connection = connection;
        }

        @Override public void run() {
            result = beginPrivateService(context, connection);
        }
    }

    private static final class FinishOnMain implements Runnable {
        final PrivateConnection connection;
        boolean requireConnected;
        int result = -1;

        FinishOnMain(PrivateConnection connection) {
            this.connection = connection;
        }

        @Override public void run() {
            Log.i("lutinrs-bp", "entering native private service finish");
            result = finishPrivateService(connection, connection.lastName,
                    connection.lastBinder, requireConnected);
            Log.i("lutinrs-bp", "returned from native private service finish");
        }
    }

    private int checkPrivateBinding(Context context) throws InterruptedException {
        final PrivateConnection connection = new PrivateConnection();
        final BeginOnMain begin = new BeginOnMain(context, connection);
        final FinishOnMain finish = new FinishOnMain(connection);
        try {
            runOnMainSync(begin);
            if (begin.result != 0) return 10 + begin.result;
            if (!connection.delivered.await(4, TimeUnit.SECONDS)) return 20;
            if (connection.callbackResult != 0 || connection.lastBinder == null) return 21;
            finish.requireConnected = true;
        } finally {
            runOnMainSync(finish);
        }
        return finish.result == 0 ? 0 : 30 + finish.result;
    }

    private static final class GeneratedStepOnMain implements Runnable {
        final Context context;
        final int step;
        final int serviceKind;
        int result = -1;

        GeneratedStepOnMain(Context context, int step, int serviceKind) {
            this.context = context;
            this.step = step;
            this.serviceKind = serviceKind;
        }

        @Override public void run() {
            result = generatedPrivateServiceStep(context, context.getClassLoader(), step, serviceKind);
        }
    }

    private int checkGeneratedConnection(Context context, int serviceKind) {
        final GeneratedStepOnMain begin = new GeneratedStepOnMain(context, 0, serviceKind);
        final GeneratedStepOnMain poll = new GeneratedStepOnMain(context, 1, serviceKind);
        final GeneratedStepOnMain finish = new GeneratedStepOnMain(context, 2, serviceKind);
        try {
            runOnMainSync(begin);
            if (begin.result != 0) return 40 + begin.result;
            long deadline = SystemClock.elapsedRealtime() + 4000;
            do {
                runOnMainSync(poll);
                if (poll.result == 0) break;
                if (poll.result != 1) return 60 + poll.result;
                SystemClock.sleep(20);
            } while (SystemClock.elapsedRealtime() < deadline);
            if (poll.result != 0) return 70;
        } finally {
            runOnMainSync(finish);
        }
        if (finish.result != 0) return 80 + finish.result;
        if (serviceKind != 2) return 0;
        final GeneratedStepOnMain unbound = new GeneratedStepOnMain(context, 3, serviceKind);
        long unbindDeadline = SystemClock.elapsedRealtime() + 4000;
        do {
            runOnMainSync(unbound);
            if (unbound.result == 0) {
                SystemClock.sleep(50);
                runOnMainSync(unbound);
                return unbound.result == 0 ? 0 : 83;
            }
            if (unbound.result != 1) return 81;
            SystemClock.sleep(20);
        } while (SystemClock.elapsedRealtime() < unbindDeadline);
        return 82;
    }

    private int checkApplicationTrim(final Context context) {
        final int[] status = { -1 };
        runOnMainSync(new Runnable() {
            @Override public void run() {
                final Application app = (Application) context.getApplicationContext();
                final ClassLoader loader = context.getClassLoader();
                Configuration payload = new Configuration(app.getResources().getConfiguration());
                payload.screenWidthDp = 689;
                payload.screenHeightDp = 417;
                payload.orientation = Configuration.ORIENTATION_LANDSCAPE;
                payload.uiMode = (payload.uiMode & ~Configuration.UI_MODE_NIGHT_MASK)
                    | Configuration.UI_MODE_NIGHT_YES;
                payload.setLocales(LocaleList.forLanguageTags("en-CA,ja-JP"));
                status[0] = trimStep(context, loader, 0);
                if (status[0] != 0) return;
                try {
                    // Explicit synthetic callback for our own application,
                    // not induced system pressure or a claim about the OS.
                    app.onTrimMemory(97);
                    app.onConfigurationChanged(payload);
                } finally {
                    status[0] = trimStep(context, loader, 1);
                }
                if (status[0] != 0) return;
                app.onTrimMemory(98);
                app.onConfigurationChanged(payload);
                status[0] = trimStep(context, loader, 2);
            }
        });
        return status[0];
    }

    private int runAudioOutputsStep(final Context context, final int phase) {
        final int[] status = { -1 };
        runOnMainSync(new Runnable() {
            @Override public void run() {
                status[0] = audioOutputsStep(context, context.getClassLoader(), phase);
            }
        });
        return status[0];
    }

    private static int checkFrameworkAudioOutputHints(Context context) {
        final AudioManager manager = context.getSystemService(AudioManager.class);
        if (manager == null) return 90;
        final String rate = manager.getProperty(AudioManager.PROPERTY_OUTPUT_SAMPLE_RATE);
        final String frames = manager.getProperty(AudioManager.PROPERTY_OUTPUT_FRAMES_PER_BUFFER);
        final int rateValue = rate == null ? 0 : Integer.parseInt(rate);
        final int frameValue = frames == null ? 0 : Integer.parseInt(frames);
        if (rateValue < 0 || frameValue < 0 || (rateValue == 0 && frameValue == 0)) return 91;
        return checkAudioOutputHints(context, rateValue, frameValue);
    }

    private int checkAudioOutputs(Context context) throws InterruptedException {
        int start = runAudioOutputsStep(context, 0);
        try {
            if (start != 0) return 100 + start;
            final long deadline = SystemClock.elapsedRealtime() + 3500;
            do {
                final int status = runAudioOutputsStep(context, 1);
                if (status == 0) return 0;
                if (status != 1) return 120 + status;
                Thread.sleep(20);
            } while (SystemClock.elapsedRealtime() < deadline);
            return 140;
        } finally {
            int ended = runAudioOutputsStep(context, 2);
            if (ended != 0) throw new IllegalStateException("audio callback removal failed");
        }
    }

    private static int compareNativeHeapCounters() {
        // Process-wide counters may change between calls. Require an SDK
        // observation bracketed by the same two Bionic counter reads.
        for (int field = 0; field < 3; field++) {
            boolean matched = false;
            for (int attempt = 0; attempt < 8; attempt++) {
                long before = nativeHeapCounter(field);
                long sdk = field == 0 ? android.os.Debug.getNativeHeapSize()
                    : (field == 1 ? android.os.Debug.getNativeHeapAllocatedSize()
                                  : android.os.Debug.getNativeHeapFreeSize());
                long after = nativeHeapCounter(field);
                if (before < 0 || after < 0 || sdk < 0) return 1;
                if (Math.min(before, after) <= sdk && sdk <= Math.max(before, after)) {
                    matched = true;
                    break;
                }
            }
            if (!matched) return field + 2;
        }
        return 0;
    }

    private static boolean reportOwnRunQueue(Bundle output) {
        final int status = checkOwnRunQueue();
        if (status == 0)
            return reportStep(output, "lutinrs_native_runqueue", "verified bounded own-thread runqueue counters and monotonic delta", 0);
        if (status == 1)
            return reportStep(output, "lutinrs_native_runqueue", "kernel returned an ambiguous all-zero own-thread schedstat row", 0);
        if (status == 2)
            return reportStep(output, "lutinrs_native_runqueue", "own-thread schedstat is not exposed by this emulator", 0);
        return reportStep(output, "lutinrs_native_runqueue", "", status);
    }

    private static boolean reportStep(Bundle output, String key, String success, int status) {
        if (status != 0) {
            output.putInt(key + "_failure", status);
            return false;
        }
        output.putString(key, success);
        return true;
    }

    private int checkOwnNotificationChannelPolicy(final Context context) {
        final int[] status = { 60 };
        runOnMainSync(new Runnable() {
            @Override public void run() {
                final String channel = "lutinrs-native-channel-policy-fixture";
                // The disposable target is modern and lacks posting permission.
                // The fixture never posts and never triggers permission UI.
                if (context.getApplicationInfo().targetSdkVersion < 33
                    || context.checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS)
                        == PackageManager.PERMISSION_GRANTED) {
                    return;
                }
                final NotificationManager manager = context.getSystemService(NotificationManager.class);
                if (manager == null || manager.getNotificationChannel(channel) != null) {
                    status[0] = 61;
                    return;
                }
                status[0] = checkNativeNotificationChannel(context, false, 0, false);
                if (status[0] != 0) return;
                try {
                    manager.createNotificationChannel(new NotificationChannel(
                        channel, "Disposable native readback", NotificationManager.IMPORTANCE_LOW));
                    final NotificationChannel reported = manager.getNotificationChannel(channel);
                    if (reported == null) {
                        status[0] = 62;
                        return;
                    }
                    status[0] = checkNativeNotificationChannel(context, true, reported.getImportance(), false);
                } finally {
                    manager.deleteNotificationChannel(channel);
                }
                if (status[0] == 0) {
                    status[0] = checkNativeNotificationChannel(context, false, 0, false);
                }
            }
        });
        return status[0];
    }

    private int checkOwnNotificationGroupPolicy(final Context context) {
        final int[] status = { 70 };
        runOnMainSync(new Runnable() {
            @Override public void run() {
                final String groupId = "lutinrs-native-channel-group-fixture";
                final String channelId = "lutinrs-native-grouped-channel-fixture";
                if (context.getApplicationInfo().targetSdkVersion < 33
                    || context.checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS)
                        == PackageManager.PERMISSION_GRANTED) {
                    return;
                }
                final NotificationManager manager = context.getSystemService(NotificationManager.class);
                if (manager == null || manager.getNotificationChannelGroup(groupId) != null
                    || manager.getNotificationChannel(channelId) != null) {
                    status[0] = 71;
                    return;
                }
                status[0] = checkNativeNotificationGroup(context, false, false);
                if (status[0] != 0) return;
                try {
                    manager.createNotificationChannelGroup(new NotificationChannelGroup(groupId, "Disposable group"));
                    final NotificationChannel channel = new NotificationChannel(
                        channelId, "Disposable grouped channel", NotificationManager.IMPORTANCE_LOW);
                    channel.setGroup(groupId);
                    manager.createNotificationChannel(channel);
                    final NotificationChannelGroup group = manager.getNotificationChannelGroup(groupId);
                    if (group == null) {
                        status[0] = 72;
                        return;
                    }
                    status[0] = checkNativeNotificationGroup(context, true, group.isBlocked());
                } finally {
                    manager.deleteNotificationChannel(channelId);
                    manager.deleteNotificationChannelGroup(groupId);
                }
                if (status[0] == 0) {
                    status[0] = checkNativeNotificationGroup(context, false, false);
                }
            }
        });
        return status[0];
    }

    private static long sdkInsetsBits(WindowInsets event) {
        long value = event.isVisible(WindowInsets.Type.ime()) ? 1 : 0;
        final Insets bars = event.getInsets(WindowInsets.Type.systemBars());
        final Insets cutout = event.getInsets(WindowInsets.Type.displayCutout());
        final Insets ime = event.getInsets(WindowInsets.Type.ime());
        for (Insets item : new Insets[] { bars, cutout, ime }) {
            for (int field : new int[] { item.left, item.top, item.right, item.bottom }) {
                if (field < 0 || field >= 32) return -4;
                value = (value << 5) | field;
            }
        }
        return value;
    }

    private static long sdkGestureInsetsBits(WindowInsets event) {
        long packed = 0;
        for (int type : new int[] { WindowInsets.Type.systemGestures(),
                                    WindowInsets.Type.mandatorySystemGestures(),
                                    WindowInsets.Type.tappableElement() }) {
            final Insets item = event.getInsets(type);
            for (int field : new int[] { item.left, item.top, item.right, item.bottom }) {
                if (field < 0 || field >= 32) return -4;
                packed = (packed << 5) | field;
            }
        }
        return packed;
    }

    private int checkWindowInsetsEvent(Context context) {
        final int[] result = { 20 };
        runOnMainSync(new Runnable() {
            @Override public void run() {
                final int bars = WindowInsets.Type.systemBars();
                final int cutout = WindowInsets.Type.displayCutout();
                final int ime = WindowInsets.Type.ime();
                final WindowInsets visible = new WindowInsets.Builder()
                    .setInsets(bars, Insets.of(2, 11, 3, 7)).setVisible(bars, true)
                    .setInsets(cutout, Insets.of(0, 3, 1, 0)).setVisible(cutout, true)
                    .setInsets(WindowInsets.Type.systemGestures(), Insets.of(4, 9, 6, 8))
                    .setVisible(WindowInsets.Type.systemGestures(), true)
                    .setInsets(WindowInsets.Type.mandatorySystemGestures(), Insets.of(1, 5, 2, 3))
                    .setVisible(WindowInsets.Type.mandatorySystemGestures(), true)
                    .setInsets(WindowInsets.Type.tappableElement(), Insets.of(6, 2, 9, 7))
                    .setVisible(WindowInsets.Type.tappableElement(), true)
                    .setInsets(ime, Insets.of(5, 0, 6, 0)).setVisible(ime, true).build();
                final WindowInsets hidden = new WindowInsets.Builder(visible)
                    .setInsets(ime, Insets.NONE).setVisible(ime, false).build();
                if (!visible.isVisible(ime) || visible.getInsets(ime).bottom != 0
                    || hidden.isVisible(ime) || decodeWindowInsets(new Object()) != -2L
                    || decodeWindowGestureInsets(new Object()) != -2L || sdkGestureInsetsBits(visible) <= 0) {
                    result[0] = 21;
                    return;
                }

                final View child = new View(context);
                if (child.isAttachedToWindow()) {
                    result[0] = 22;
                    return;
                }
                final int[] callbacks = { 0 };
                final boolean[] exact = { true };
                child.setOnApplyWindowInsetsListener(new View.OnApplyWindowInsetsListener() {
                    @Override public WindowInsets onApplyWindowInsets(View view, WindowInsets event) {
                        callbacks[0]++;
                        final long expected = sdkInsetsBits(event);
                        final long gestures = sdkGestureInsetsBits(event);
                        exact[0] &= view == child && expected >= 0 && decodeWindowInsets(event) == expected
                            && gestures > 0 && decodeWindowGestureInsets(event) == gestures;
                        return callbacks[0] == 1 ? WindowInsets.CONSUMED : event;
                    }
                });
                final WindowInsets first = child.dispatchApplyWindowInsets(visible);
                final WindowInsets second = child.dispatchApplyWindowInsets(hidden);
                result[0] = exact[0] && callbacks[0] == 2
                    && first == WindowInsets.CONSUMED && second == hidden ? 0 : 23;
            }
        });
        return result[0];
    }

    private static int checkAnimationSnapshot(WindowInsetsAnimation value) {
        return checkWindowInsetsAnimation(value, value.getTypeMask(), value.getDurationMillis(),
                                          value.getFraction(), value.getInterpolatedFraction());
    }

    private int checkBorrowedInsetsAnimation() {
        final int[] result = { 24 };
        runOnMainSync(new Runnable() {
            @Override public void run() {
                final int types = WindowInsets.Type.ime() | WindowInsets.Type.statusBars();
                WindowInsetsAnimation animation = new WindowInsetsAnimation(types, new OvershootInterpolator(2), 350);
                animation.setFraction(0.8f);
                WindowInsetsAnimation unknown = new WindowInsetsAnimation(WindowInsets.Type.ime(), null, -1);
                unknown.setFraction(0.25f);
                if (animation.getInterpolatedFraction() <= 1.0f || unknown.getDurationMillis() != -1
                    || checkAnimationSnapshot(animation) != 0 || checkAnimationSnapshot(unknown) != 0
                    || checkWindowInsetsAnimation(new Object(), 0, 0L, 0.0f, 0.0f) != -2) return;

                final IllegalStateException original = new IllegalStateException("fixture interpolator rejection");
                final WindowInsetsAnimation throwing = new WindowInsetsAnimation(types,
                    new android.view.animation.Interpolator() {
                        @Override public float getInterpolation(float input) { throw original; }
                    }, 200);
                throwing.setFraction(0.5f);
                try {
                    checkWindowInsetsAnimation(throwing, types, 200L, 0.5f, 0.0f);
                } catch (IllegalStateException received) {
                    if (received == original) result[0] = 0;
                }
            }
        });
        return result[0];
    }

    private static int compareBatterySnapshot(Context context) {
        // A real broadcast can change between samples. Retry a bounded number
        // of SDK/native comparisons rather than changing any battery setting.
        int nativeStatus = 24;
        for (int retry = 0; retry < 3; retry++) {
            final Intent value = context.registerReceiver(null, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
            if (value == null) return 25;
            nativeStatus = checkBatterySnapshot(context,
                value.getIntExtra(BatteryManager.EXTRA_LEVEL, Integer.MIN_VALUE),
                value.getIntExtra(BatteryManager.EXTRA_SCALE, Integer.MIN_VALUE),
                value.getIntExtra(BatteryManager.EXTRA_STATUS, Integer.MIN_VALUE),
                value.getIntExtra(BatteryManager.EXTRA_PLUGGED, Integer.MIN_VALUE));
            if (nativeStatus == 0) return 0;
        }
        return nativeStatus;
    }

    public static final class InertJobService extends JobService {
        @Override public boolean onStartJob(JobParameters params) { return false; }
        @Override public boolean onStopJob(JobParameters params) { return false; }
    }

    private static int compareMotionPreflight(Context context) {
        final SensorManager manager = context.getSystemService(SensorManager.class);
        if (manager == null || manager.getDefaultSensor(Sensor.TYPE_ACCELEROMETER) == null) return 1;
        for (boolean gyro : new boolean[] {false, true}) {
            final int type = gyro ? Sensor.TYPE_GYROSCOPE : Sensor.TYPE_ACCELEROMETER;
            for (int pick = 0; pick < 3; pick++) {
                final Sensor sensor = pick == 0 ? manager.getDefaultSensor(type)
                    : manager.getDefaultSensor(type, pick == 1);
                final int checked;
                if (sensor == null) {
                    checked = checkMotionPreflight(context, gyro, pick, -1, 0, 0, 0f, 0,
                                                   false, 0, false, false);
                } else {
                    checked = checkMotionPreflight(context, gyro, pick,
                        sensor.getFifoMaxEventCount(), sensor.getFifoReservedEventCount(),
                        sensor.getMinDelay(), sensor.getResolution(), sensor.getReportingMode(),
                        sensor.isWakeUpSensor(), sensor.getHighestDirectReportRateLevel(),
                        sensor.isDirectChannelTypeSupported(SensorDirectChannel.TYPE_MEMORY_FILE),
                        sensor.isDirectChannelTypeSupported(SensorDirectChannel.TYPE_HARDWARE_BUFFER));
                }
                if (checked != 0) return checked;
            }
        }
        return 0;
    }

    private static int compareHapticDurations(Context context) {
        final VibratorManager manager = context.getSystemService(VibratorManager.class);
        if (manager == null) return 1;
        final Vibrator vibrator = manager.getDefaultVibrator();
        final int[] durations = vibrator.getPrimitiveDurations(
            VibrationEffect.Composition.PRIMITIVE_LOW_TICK,
            VibrationEffect.Composition.PRIMITIVE_CLICK,
            VibrationEffect.Composition.PRIMITIVE_QUICK_RISE,
            VibrationEffect.Composition.PRIMITIVE_LOW_TICK);
        if (durations.length != 4) return 2;
        return checkHapticDurations(vibrator, durations[0], durations[1], durations[2], durations[3]);
    }

    private static int compareHapticSupport(Context context) {
        final VibratorManager manager = context.getSystemService(VibratorManager.class);
        if (manager == null) return 1;
        final Vibrator vibrator = manager.getDefaultVibrator();
        final int[] support = vibrator.areEffectsSupported(
            VibrationEffect.EFFECT_TICK, VibrationEffect.EFFECT_CLICK,
            VibrationEffect.EFFECT_HEAVY_CLICK, VibrationEffect.EFFECT_DOUBLE_CLICK,
            VibrationEffect.EFFECT_TICK);
        if (support.length != 5) return 2;
        return checkHapticSupport(vibrator, new Object(), support[0], support[1],
                                  support[2], support[3], support[4]);
    }

    private static int compareJobReason(Context context) {
        final JobScheduler defaultScheduler = context.getSystemService(JobScheduler.class);
        if (defaultScheduler == null) return 1;
        final JobScheduler scoped = defaultScheduler.forNamespace("lutinrs-reason-fixture");
        final int jobId = 127941;
        final int absent = JobScheduler.PENDING_JOB_REASON_INVALID_JOB_ID;
        final ComponentName service = new ComponentName(context, InertJobService.class);
        final JobInfo job = new JobInfo.Builder(jobId, service)
            .setMinimumLatency(TimeUnit.HOURS.toMillis(1))
            .build();
        try {
            if (scoped.schedule(job) != JobScheduler.RESULT_SUCCESS) return 2;
            final int expected = scoped.getPendingJobReason(jobId);
            if (expected < 0 || checkJobReason(scoped, jobId, expected) != 0) return 3;
            if (defaultScheduler.getPendingJobReason(jobId) != absent
                || checkJobReason(defaultScheduler, jobId, absent) != 0) return 4;
            if (checkJobReason(new Object(), jobId, Integer.MIN_VALUE) != 0) return 5;
            return checkJobReason(scoped, jobId + 1, absent);
        } finally {
            scoped.cancel(jobId);
        }
    }

    private static int compareApplicationIdentity(Context context) {
        final Context application = context.getApplicationContext();
        if (!(application instanceof Application)) return 1;
        if (checkProcessApplication(context, application, 0) != 0) return 2;
        final Context nullApplication = new ContextWrapper(context) {
            @Override public Context getApplicationContext() { return null; }
        };
        final Context wrapperInsteadOfApplication = new ContextWrapper(context) {
            @Override public Context getApplicationContext() { return this; }
        };
        if (checkProcessApplication(nullApplication, null, 1) != 0
            || checkProcessApplication(wrapperInsteadOfApplication, null, 2) != 0
            || checkProcessApplication(new Object(), null, 3) != 0) return 3;
        final RuntimeException failure = new IllegalStateException("application context fixture");
        final Context throwing = new ContextWrapper(context) {
            @Override public Context getApplicationContext() { throw failure; }
        };
        try {
            checkProcessApplication(throwing, null, 4);
            return 4;
        } catch (RuntimeException observed) {
            return observed == failure ? 0 : 5;
        }
    }

    private static int compareDeviceProtectedContext(final Context context) {
        String originalDataDir = context.getDataDir().getAbsolutePath();
        boolean originalScope = context.isDeviceProtectedStorage();
        Context expected = context.createDeviceProtectedStorageContext();
        Context created = makeDeviceProtectedContext(context);
        if (created == null || !created.isDeviceProtectedStorage()
                || !created.getPackageName().equals(context.getPackageName())
                || !created.getDataDir().equals(expected.getDataDir())
                || context.isDeviceProtectedStorage() != originalScope
                || !context.getDataDir().getAbsolutePath().equals(originalDataDir)
                || (!originalScope && created.getDataDir().equals(context.getDataDir())))
            return 1;
        Context invalidScope = new android.content.ContextWrapper(context) {
            @Override public Context createDeviceProtectedStorageContext() { return context; }
        };
        if (makeDeviceProtectedContext(new Object()) != null
                || (!originalScope && makeDeviceProtectedContext(invalidScope) != null))
            return 2;
        final RuntimeException sentinel = new IllegalStateException("fixture device context creation refusal");
        Context throwing = new android.content.ContextWrapper(context) {
            @Override public Context createDeviceProtectedStorageContext() { throw sentinel; }
        };
        try {
            makeDeviceProtectedContext(throwing);
            return 3;
        } catch (RuntimeException failure) {
            return failure == sentinel ? 0 : 4;
        }
    }

    private static int compareDirectBoot(Context context) {
        final Context device = context.createDeviceProtectedStorageContext();
        if (!device.isDeviceProtectedStorage()) return 1;
        for (Context sample : new Context[] {context, device}) {
            final UserManager manager = sample.getSystemService(UserManager.class);
            final int scope = sample.isDeviceProtectedStorage() ? 4 : 0;
            final int expected = scope + (manager == null ? 0 : manager.isUserUnlocked() ? 2 : 1);
            if (checkDirectBoot(sample) != expected) return 2;
        }
        if (checkDirectBoot(new Object()) != -1) return 3;
        final Context noService = new ContextWrapper(device) {
            @Override public Object getSystemService(String name) {
                return Context.USER_SERVICE.equals(name) ? null : super.getSystemService(name);
            }
        };
        if (checkDirectBoot(noService) != 4) return 4;
        final RuntimeException expected = new IllegalStateException("direct-boot fixture");
        final Context throwing = new ContextWrapper(device) {
            @Override public Object getSystemService(String name) {
                if (Context.USER_SERVICE.equals(name)) throw expected;
                return super.getSystemService(name);
            }
        };
        try {
            checkDirectBoot(throwing);
            return 5;
        } catch (RuntimeException observed) {
            return observed == expected ? 0 : 6;
        }
    }

    private static int compareBackgroundPolicy(Context context) {
        final ActivityManager activity = context.getSystemService(ActivityManager.class);
        final UsageStatsManager usage = context.getSystemService(UsageStatsManager.class);
        if (activity == null) return 27;
        int status = 28;
        for (int attempt = 0; attempt < 3; attempt++) {
            status = checkBackgroundPolicy(context, new Object(), activity.isBackgroundRestricted(),
                                           usage == null ? Integer.MIN_VALUE : usage.getAppStandbyBucket());
            if (status == 0) return 0;
        }
        return status;
    }

    private boolean checkNativeResourceContracts(Bundle output, Context context) throws InterruptedException {
        // The snapshot runs on the instrumentation thread after the listener was retired.
        return reportStep(output, "lutinrs_battery_snapshot",
                          "verified read-only sticky battery snapshot against the Android SDK without a receiver",
                          compareBatterySnapshot(context))
            && reportStep(output, "lutinrs_app_background_policy",
                          "verified own background restrictions and standby bucket via public SDK without policy changes",
                          compareBackgroundPolicy(context))
            && reportStep(output, "lutinrs_device_protected_context",
                          "verified exact app device-protected Context and unchanged source without data migration",
                          compareDeviceProtectedContext(context))
            && reportStep(output, "lutinrs_boot_preference_namespaces",
                          "verified separate same-name app preference values before fixture cleanup on an unlocked emulator",
                          verifyBootPreferenceNamespaces(context))
            && reportStep(output, "lutinrs_direct_boot_state",
                          "verified app Direct Boot storage scope, absent service and exception identity",
                          compareDirectBoot(context))
            && reportOwnRunQueue(output)
            && reportStep(output, "lutinrs_native_heap",
                          "verified native allocator size allocated and free counters against Android Debug", compareNativeHeapCounters())
            && reportStep(output, "lutinrs_process_resident_estimate",
                          "verified bounded own-process statm estimate scaled by the current native page size", checkOwnResidentEstimate())
            && reportStep(output, "lutinrs_native_thread_label",
                          "verified only a disposable worker receives a scoped native label and its original label is restored",
                          checkNativeThreadLabel())
            && reportStep(output, "lutinrs_native_thread_scheduling",
                          "verified native calling-thread priority matches Android without changing scheduler policy",
                          checkThreadScheduling(android.os.Process.getThreadPriority(android.os.Process.myTid())))
            && reportStep(output, "lutinrs_process_application_identity",
                          "verified exact Application identity, no Activity fallback, and original throwable on ART",
                          compareApplicationIdentity(context))
            && reportStep(output, "lutinrs_weak_application_reference",
                          "verified real weak JNI promotion and independent local ownership after weak release",
                          checkWeakApplication(context, (Application) context.getApplicationContext()))
            && reportStep(output, "lutinrs_app_job_reason",
                          "verified one pending app job against the Android SDK in its exact namespace",
                          compareJobReason(context))
            && reportStep(output, "lutinrs_haptic_effect_support",
                          "verified bounded native haptic effect support against Android without starting vibration",
                          compareHapticSupport(context))
            && reportStep(output, "lutinrs_haptic_primitive_durations",
                          "verified ordered primitive duration estimates and unsupported sentinels without vibration",
                          compareHapticDurations(context))
            && reportStep(output, "lutinrs_motion_sensor_preflight",
                          "verified native motion sensor preflight against SDK without creating a sensor queue",
                          compareMotionPreflight(context))
            && reportStep(output, "lutinrs_borrowed_window_insets",
                          "verified exact app-view WindowInsets and gesture geometries without changing listener return",
                          checkWindowInsetsEvent(context))
            && reportStep(output, "lutinrs_borrowed_window_animation",
                          "verified SDK animation progress, custom overshoot, unspecified duration and exception identity on ART",
                          checkBorrowedInsetsAnimation())
            && reportStep(output, "lutinrs_audio_output_inventory",
                          "verified Android-delivered output categories and retired listener suppression on ART",
                          checkAudioOutputs(context))
            && reportStep(output, "lutinrs_audio_output_snapshot",
                          "verified connected output snapshot without listener on ART",
                          checkAudioOutputSnapshot(context))
            && reportStep(output, "lutinrs_audio_output_hints",
                          "verified typed output hints match Android framework on ART",
                          checkFrameworkAudioOutputHints(context))
            && reportStep(output, "lutinrs_app_fd_batch",
                          "verified ordered native FD batch and Looper readiness on Android", checkAppFdBatch())
            && reportStep(output, "lutinrs_app_fd_cancel",
                          "verified eventfd cancellation preserves a queued descriptor batch on Android",
                          checkAppFdBatchCancellation())
            && reportStep(output, "lutinrs_native_fence_cancel",
                          "verified eventfd cancellation leaves a real GPU sync file usable on Android",
                          checkNativeFenceCancellation())
            && reportStep(output, "lutinrs_app_stage_cancel",
                          "verified cancelled pipe wait preserves private staged bytes and publication on Android",
                          checkCancellableStage(context))
            && reportStep(output, "lutinrs_wall_clock_timer",
                          "verified an app-owned wall-clock deadline delivers one native readiness event without changing the clock",
                          checkWallClockTimer())
            && reportStep(output, "lutinrs_phase_timer",
                          "verified coalesced absolute timer ticks stay on their native phase on Android",
                          checkPhaseAlignedTimer())
            && reportStep(output, "lutinrs_phase_timer_cancel",
                          "verified cancelling a timer wait preserves pending ticks and native phase on Android",
                          checkPhaseTimerCancellation())
            && reportStep(output, "lutinrs_pipe_occupancy",
                          "verified private pipe capacity and queued bytes without consuming data on Android",
                          checkPipeOccupancy())
            && reportStep(output, "lutinrs_pipe_capacity_request",
                          "verified bounded private pipe capacity request preserves queued bytes on Android",
                          checkPipeCapacityRequest())
            && reportStep(output, "lutinrs_published_sparse_file",
                          "verified app-private sparse extent and stable old inode and reader cursor on Android",
                          checkPublishedSparseFile(context))
            && reportStep(output, "lutinrs_staged_clear",
                          "verified native range clearing preserves stage size cursor and old publication on Android",
                          checkStagedClear(context))
            && reportStep(output, "lutinrs_image_source_header",
                          "verified native PNG and JPEG source headers without decoding pixels on Android",
                          checkImageSourceHeader())
            && reportStep(output, "lutinrs_image_source_reuse",
                          "verified native header-to-cropped pixel decode through one owned Android decoder",
                          checkImageSourceReuse())
            && reportStep(output, "lutinrs_codec_config_length",
                          "verified bounded codec configuration sizes without copying native payload on Android",
                          checkCodecConfigLength(context))
            && reportStep(output, "lutinrs_sparse_stage_copy",
                          "verified sparse staged copy preserves disjoint extents, holes and explicit publication on Android",
                          checkSparseStageCopy(context))
            && reportStep(output, "lutinrs_avc_track_duration",
                          "verified exact 64-bit AVC track duration without selecting or advancing on Android",
                          checkAvcTrackDuration(context))
            && reportStep(output, "lutinrs_own_dialer_role",
                          "verified read-only dialer role state for the calling app without requesting a role on Android",
                          verifyOwnDialerRole(context))
            && reportStep(output, "lutinrs_device_telecom_features",
                          "verified static Telecom and calling feature declarations without SIM or call access on Android",
                          checkDeviceTelecomFeatures(context, new Object(), expectedDeviceTelecomFeatures(context)))
            && reportStep(output, "lutinrs_avc_track_color",
                          "verified native AVC color metadata selects only its explicit limited BT709 SDR matrix on Android",
                          checkAvcTrackColor(context))
            && reportStep(output, "lutinrs_decoded_codec_sdr",
                          "verified decoded AVC SDR color drives byte-identical caller RGBA and hardware buffer on Android",
                          checkDecodedCodecSdr(context))
            && reportStep(output, "lutinrs_yuv_full_range", "verified explicit full-range BT601 and BT709 synthetic odd-crop conversion and untouched padding", checkFullRangeYuvSdr())
            && reportStep(output, "lutinrs_p010_full_range", "verified explicit full-range P010 odd-crop conversion into exact packed RGBA10 words", checkFullRangeP010())
            && reportStep(output, "lutinrs_codec_regular_fixture",
                          "verified codec probes on regular files independently of strict memfd",
                          0)
            && reportStep(output, "lutinrs_own_notification_channel",
                          "verified absent and existing own notification channel policy without posting on Android",
                          checkOwnNotificationChannelPolicy(context))
            && reportStep(output, "lutinrs_own_notification_group",
                          "verified own notification channel group state without posting or requesting permission on Android",
                          checkOwnNotificationGroupPolicy(context))
            && reportStep(output, "lutinrs_elapsed_clock_offset",
                          "verified chronological native clock-offset bounds without forcing suspend on Android",
                          checkClockOffsetChange());
    }

    private static int expectedDeviceTelecomFeatures(Context context) {
        PackageManager pm = context.getPackageManager();
        int radio = pm.hasSystemFeature(PackageManager.FEATURE_TELEPHONY) ? (1 << 4) : 0;
        if (Build.VERSION.SDK_INT < 33) return radio;
        int telecom = pm.hasSystemFeature(PackageManager.FEATURE_TELECOM) ? 2 : 1;
        int calling = pm.hasSystemFeature(PackageManager.FEATURE_TELEPHONY_CALLING) ? 2 : 1;
        return radio | (calling << 2) | telecom;
    }

    private static int expectedOwnDialerRole(Context context) {
        if (Build.VERSION.SDK_INT < 29) return 0;
        RoleManager manager = context.getSystemService(RoleManager.class);
        if (manager == null) return 1;
        if (!manager.isRoleAvailable(RoleManager.ROLE_DIALER)) return 2;
        return manager.isRoleHeld(RoleManager.ROLE_DIALER) ? 4 : 3;
    }

    private static int verifyOwnDialerRole(Context context) {
        int expected = expectedOwnDialerRole(context);
        // The disposable package must not acquire or be given this role.
        if (expected == 4) return 5;
        int result = checkOwnDialerRole(context, new Object(), expected);
        if (result != 0) return result;
        return expectedOwnDialerRole(context) == expected ? 0 : 6;
    }

    @Override public void onCreate(Bundle extras) {
        super.onCreate(extras);
        start();
    }

    private static boolean verifyPublicCallIdContract() {
        try {
            return android.telecom.CallControl.class.getMethod("getCallId").getReturnType() == android.os.ParcelUuid.class
                    && android.os.ParcelUuid.class.getMethod("getUuid").getReturnType() == java.util.UUID.class
                    && java.util.UUID.class.getMethod("getMostSignificantBits").getReturnType() == long.class
                    && java.util.UUID.class.getMethod("getLeastSignificantBits").getReturnType() == long.class;
        } catch (ReflectiveOperationException missing) {
            return false;
        }
    }

    @Override public void onStart() {
        Bundle output = new Bundle();
        int result = Activity.RESULT_CANCELED;
        try {
            System.loadLibrary("lutinrs_runnable_demo");
            int status = checkProtectedBinding(getTargetContext());
            if (status == 0) {
                output.putString("lutinrs_binding", "verified own protected Telecom service resolution on ART");
                output.putString("lutinrs_private_service", "verified exact own non-exported service preflight without binding");
                output.putString("lutinrs_own_account", "verified absent prepared own Telecom account on ART");
                if (Build.VERSION.SDK_INT >= 34 && verifyPublicCallIdContract()) {
                    output.putString("lutinrs_voip_call_id_contract", "verified public CallControl ParcelUuid and UUID getter signatures without creating a call");
                }
                int privateStatus = checkPrivateBinding(getTargetContext());
                if (privateStatus == 0) {
                    output.putString("lutinrs_private_bind", "verified same-app bind delivery and one-shot unbind on ART");
                    output.putString("lutinrs_private_binder_lease", "verified exact connected Binder and absence after unbind on ART");
                    output.putString("lutinrs_private_ndk_binder", "verified same-process Java Binder NDK round trip and scoped release on ART");
                    int generatedStatus = checkGeneratedConnection(getTargetContext(), 0);
                    if (generatedStatus == 0) {
                        output.putString("lutinrs_generated_private_bind", "verified Rust-generated ServiceConnection binder delivery and release on ART");
                        int nullStatus = checkGeneratedConnection(getTargetContext(), 1);
                        if (nullStatus == 0) {
                            output.putString("lutinrs_null_private_bind", "verified accepted private bind with terminal onNullBinding and release on ART");
                            int rustStatus = checkGeneratedConnection(getTargetContext(), 2);
                            if (rustStatus == 0) {
                                output.putString("lutinrs_rust_service_bind", "verified Rust-generated Service returned its app-local NDK Binder on ART");
                                // Recheck the Java-owned Binder now that the real Rust
                                // endpoint class exists, not just with an empty class slot.
                                int foreignStatus = checkPrivateBinding(getTargetContext());
                                if (foreignStatus == 0) {
                                    output.putString("lutinrs_rust_service_scalar", "verified NDK Parcel scalar reply, typed rejection, and wrong-class refusal on ART");
                                    output.putString("lutinrs_rust_service_unbind", "verified Android main-thread Rust Service onUnbind exactly once on ART");
                                    GeneratedStepOnMain sealed = new GeneratedStepOnMain(getTargetContext(), 4, 2);
                                    runOnMainSync(sealed);
                                    if (sealed.result == 0) {
                                        output.putString("lutinrs_rust_service_sealed", "verified bounded sealed FD request and reply surviving unbind on ART");
                                    } else if (sealed.result == 1) {
                                        output.putString("lutinrs_rust_service_sealed_unavailable", "strict memfd unavailable; ordinary Rust Binder and unbind verified independently");
                                    } else {
                                        output.putInt("lutinrs_rust_service_sealed_failure", sealed.result);
                                        finish(Activity.RESULT_CANCELED, output);
                                        return;
                                    }
                                    int trimStatus = checkApplicationTrim(getTargetContext());
                                    if (trimStatus == 0) {
                                        output.putString("lutinrs_app_trim", "verified own Application synthetic trim callback and exact removal on ART");
                                        output.putString("lutinrs_app_config_payload", "verified exact synthetic Application configuration payload on ART");
                                        if (checkNativeResourceContracts(output, getTargetContext())) {
                                            result = Activity.RESULT_OK;
                                        }
                                    } else {
                                        output.putInt("lutinrs_app_trim_failure", trimStatus);
                                    }
                                } else {
                                    output.putInt("lutinrs_rust_service_scalar_failure", foreignStatus);
                                }
                            } else {
                                output.putInt("lutinrs_rust_service_bind_failure", rustStatus);
                            }
                        } else {
                            output.putInt("lutinrs_null_private_bind_failure", nullStatus);
                        }
                    } else {
                        output.putInt("lutinrs_generated_private_bind_failure", generatedStatus);
                    }
                } else {
                    output.putInt("lutinrs_private_bind_failure", privateStatus);
                }
            } else {
                output.putInt("lutinrs_binding_failure", status);
            }
        } catch (InterruptedException exception) {
            Thread.currentThread().interrupt();
            output.putString("lutinrs_private_bind_failure", "interrupted");
        } catch (RuntimeException | LinkageError exception) {
            output.putString("lutinrs_binding_failure", exception.getClass().getSimpleName());
        }
        finish(result, output);
    }
}
