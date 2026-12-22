// Host verification ABI stub only. Never packaged into an APK.
package android.content;
public interface SharedPreferences {
    String getString(String key, String fallback);
    int getInt(String key, int fallback);
    float getFloat(String key, float fallback);
    long getLong(String key, long fallback);
    boolean getBoolean(String key, boolean fallback);
    boolean contains(String key);
    Editor edit();
    interface Editor {
        Editor putString(String key, String value);
        Editor putInt(String key, int value);
        Editor putFloat(String key, float value);
        Editor putLong(String key, long value);
        Editor putBoolean(String key, boolean value);
        Editor remove(String key);
        void apply();
        boolean commit();
    }
}
