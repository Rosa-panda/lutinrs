// Verification-only app-local Intent ABI stub.
package android.content;
import java.util.HashMap;
import java.util.Map;
public final class Intent {
    public String targetPackage;
    public String targetClass;
    private String action;
    private final Map<String,Object> extras = new HashMap<>();
    public Intent() {}
    public Intent setClassName(Context context, String name) {
        targetPackage = context.getPackageName();
        targetClass = name;
        return this;
    }
    public Intent setAction(String value) { action = value; return this; }
    public String getAction() { return action; }
    public String getDataString() { return null; }
    public String getType() { return null; }
    public Intent putExtra(String name, String value) { extras.put(name, value); return this; }
    public Intent putExtra(String name, int value) { extras.put(name, value); return this; }
    public Intent putExtra(String name, long value) { extras.put(name, value); return this; }
    public Intent putExtra(String name, boolean value) { extras.put(name, value); return this; }
    public String getStringExtra(String name) { return (String) extras.get(name); }
    public int getIntExtra(String name, int fallback) { return (Integer) extras.getOrDefault(name, fallback); }
    public long getLongExtra(String name, long fallback) { return (Long) extras.getOrDefault(name, fallback); }
    public boolean getBooleanExtra(String name, boolean fallback) { return (Boolean) extras.getOrDefault(name, fallback); }
    public boolean hasExtra(String name) { return extras.containsKey(name); }
}
