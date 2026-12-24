// Host verification ABI stub only; no Android disk or lifecycle semantics.
package android.content;
import java.util.HashMap;
import java.util.Map;
public class Context {
    private final ContentResolver resolver = new ContentResolver();
    public ContentResolver getContentResolver() { return resolver; }
    public void setSyntheticFd(int fd) { resolver.fd=fd; }
    public android.view.Display getDisplay() { return new android.view.Display(); }
    public Intent lastBroadcast;
    public void sendBroadcast(Intent intent) { lastBroadcast = intent; }
    private final ClipboardManager clipboard = new ClipboardManager();
    public boolean allowNetworkState;
    public boolean allowOwnCalls;
    public boolean allowAudioSettings;
    public java.util.concurrent.Executor getMainExecutor() { return Runnable::run; }
    public boolean provideCamera = true;
    public final android.hardware.camera2.CameraManager camera = new android.hardware.camera2.CameraManager();
    public final android.media.AudioManager audio = new android.media.AudioManager();
    public boolean allowNotifications;
    public final android.app.UiModeManager uiMode = new android.app.UiModeManager();
    public final android.app.LocaleManager locale = new android.app.LocaleManager();
    public final android.app.NotificationManager notifications = new android.app.NotificationManager();
    public final android.net.ConnectivityManager connectivity = new android.net.ConnectivityManager();
    public final android.telecom.TelecomManager ownTelecom = new android.telecom.TelecomManager();
    public <T> T getSystemService(Class<T> type) {
        if (provideCamera && type == android.hardware.camera2.CameraManager.class) return type.cast(camera);
        return type == android.media.AudioManager.class ? type.cast(audio) : null;
    }
    public Object getSystemService(String name) {
        if (name.equals("telecom")) return ownTelecom;
        return name.equals("clipboard") ? clipboard : name.equals("activity") ? new android.app.ActivityManager() : name.equals("power") ? new android.os.PowerManager() : name.equals("connectivity") ? connectivity : name.equals("notification") ? notifications : name.equals("locale") ? locale : name.equals("uimode") ? uiMode : name.equals("audio") ? audio : null;
    }
    public java.io.File getFilesDir() { return new java.io.File("/fixture/files"); }
    public java.io.File getCacheDir() { return new java.io.File("/fixture/cache"); }
    public java.io.File getExternalFilesDir(String type) {
        if (type != null) throw new IllegalArgumentException("expected base external files");
        return new java.io.File("/fixture/external/files");
    }
    public java.io.File getExternalCacheDir() { return null; }
    public java.io.File[] getExternalFilesDirs(String type) {
        return new java.io.File[]{getExternalFilesDir(type), null, new java.io.File("/fixture/secondary/文件")};
    }
    public java.io.File[] getExternalCacheDirs() {
        return new java.io.File[]{null, new java.io.File("/fixture/secondary/cache")};
    }
    public int checkSelfPermission(String permission) {
        return (allowOwnCalls && permission.equals("android.permission.MANAGE_OWN_CALLS")) || (allowAudioSettings && permission.equals("android.permission.MODIFY_AUDIO_SETTINGS")) || permission.equals("dev.fixture.GRANTED") || (allowNetworkState && permission.equals("android.permission.ACCESS_NETWORK_STATE")) || (allowNotifications && permission.equals("android.permission.POST_NOTIFICATIONS")) ? 0 : -1;
    }
    public android.content.res.Resources getResources() { return new android.content.res.Resources(); }
    public ClassLoader getClassLoader() { return getClass().getClassLoader(); }
    public String getPackageName() { return "dev.lutinrs.fixture"; }
    public android.content.pm.ApplicationInfo getApplicationInfo() {
        return new android.content.pm.ApplicationInfo();
    }
    public final android.content.pm.PackageManager ownPackageManager =
            new android.content.pm.PackageManager();
    public android.content.pm.PackageManager getPackageManager() { return ownPackageManager; }
    public int privateBindMode;
    public int privateBindRequests;
    public int privateUnbindRequests;
    private ServiceConnection privateConnection;
    public boolean bindService(Intent intent, ServiceConnection connection, int flags) {
        if (!getPackageName().equals(intent.targetPackage)
                || !"dev.lutinrs.fixture.PrivateWorker".equals(intent.targetClass)
                || flags != 1 || privateConnection != null) {
            throw new IllegalArgumentException("expected one explicit own app binding");
        }
        privateBindRequests++;
        privateConnection = connection;
        if (privateBindMode == 2) throw new IllegalStateException("fixture bind exception after dispatcher setup");
        return privateBindMode == 0;
    }
    public void unbindService(ServiceConnection connection) {
        if (connection != privateConnection) throw new IllegalArgumentException("wrong connection identity");
        privateConnection = null;
        privateUnbindRequests++;
    }

    private final Map<String, SharedPreferences> files = new HashMap<>();
    public SharedPreferences getSharedPreferences(String name, int mode) {
        if (mode != 0) throw new IllegalArgumentException("must be MODE_PRIVATE");
        return files.computeIfAbsent(name, ignored -> new MemoryPreferences());
    }
    private static final class MemoryPreferences implements SharedPreferences {
        private final Map<String, Object> values = new HashMap<>();
        @SuppressWarnings("unchecked") @Override public java.util.Set<String> getStringSet(String key, java.util.Set<String> fallback) { return (java.util.Set<String>) values.getOrDefault(key, fallback); }
        @Override public String getString(String key, String fallback) { return (String) values.getOrDefault(key, fallback); }
        @Override public int getInt(String key, int fallback) { return (Integer) values.getOrDefault(key, fallback); }
        @Override public float getFloat(String key, float fallback) { return (Float) values.getOrDefault(key, fallback); }
        @Override public long getLong(String key, long fallback) { return (Long) values.getOrDefault(key, fallback); }
        @Override public boolean getBoolean(String key, boolean fallback) { return (Boolean) values.getOrDefault(key, fallback); }
        @Override public boolean contains(String key) { return values.containsKey(key); }
        @Override public Editor edit() {
            return new Editor() {
                private final Map<String, Object> pending = new HashMap<>();
                private boolean clear;
                @Override public Editor clear() { clear=true; return this; }
                @Override public Editor putStringSet(String key, java.util.Set<String> value) { pending.put(key, new java.util.HashSet<>(value)); return this; }
                @Override public Editor putString(String key, String value) { pending.put(key, value); return this; }
                @Override public Editor putInt(String key, int value) { pending.put(key, value); return this; }
                @Override public Editor putFloat(String key, float value) { pending.put(key, value); return this; }
                @Override public Editor putLong(String key, long value) { pending.put(key, value); return this; }
                @Override public Editor putBoolean(String key, boolean value) { pending.put(key, value); return this; }
                @Override public Editor remove(String key) { pending.put(key, null); return this; }
                @Override public void apply() {
                    if (clear) values.clear();
                    for (var entry : pending.entrySet()) {
                        if (entry.getValue() == null) values.remove(entry.getKey());
                        else values.put(entry.getKey(), entry.getValue());
                    }
                }
                @Override public boolean commit() { apply(); return true; }
            };
        }
    }
}
