// Verification-only app-local Intent ABI stub.
package android.content;
import java.util.HashMap;
import java.util.Map;
public final class Intent {
    public String targetPackage;
    public String targetClass;
    private String action;
    private String mime;
    private android.net.Uri data;
    public String category;
    public String syntheticData;
    public int syntheticFlags;
    public int getFlags() { return syntheticFlags; }
    public Intent chooserPayload;
    public ClipData clipData;
    private final Map<String,Object> extras = new HashMap<>();
    public Intent() {}
    public Intent(String action) { this.action=action; }
    public Intent(Intent other) {
        targetPackage = other.targetPackage;
        targetClass = other.targetClass;
        action = other.action;
        mime = other.mime;
        data = other.data;
        category = other.category;
        syntheticData = other.syntheticData;
        syntheticFlags = other.syntheticFlags;
        clipData = other.clipData;
        extras.putAll(other.extras);
    }
    public Intent(String action, android.net.Uri data) {
        this.action=action;
        this.data=data;
    }
    public android.net.Uri getData() { return data; }
    public Intent addCategory(String value) { category=value; return this; }
    public Intent setType(String value) { mime=value; return this; }
    public static Intent createChooser(Intent payload, CharSequence title) {
        Intent value = new Intent("android.intent.action.CHOOSER");
        value.chooserPayload = payload;
        value.clipData = payload.clipData;
        value.syntheticFlags = payload.syntheticFlags & (1 | 2 | 64 | 128);
        return value;
    }
    public Intent setClassName(Context context, String name) {
        targetPackage = context.getPackageName();
        targetClass = name;
        return this;
    }
    public Intent setAction(String value) { action = value; return this; }
    public Intent setPackage(String value) { targetPackage = value; return this; }
    public String getAction() { return action; }
    public String getDataString() { return syntheticData; }
    public String getType() { return mime; }
    public Intent putExtra(String name, String value) { extras.put(name, value); return this; }
    public Intent putExtra(String name, android.os.Parcelable value) { extras.put(name, value); return this; }
    public Object fixtureExtra(String name) { return extras.get(name); }
    public Intent addFlags(int flags) { syntheticFlags |= flags; return this; }
    public void setClipData(ClipData value) { clipData = value; }
    public int fixtureClipReads;
    public ClipData getClipData() { fixtureClipReads++; return clipData; }
    public Intent putExtra(String name, int value) { extras.put(name, value); return this; }
    public Intent putExtra(String name, long value) { extras.put(name, value); return this; }
    public Intent putExtra(String name, boolean value) { extras.put(name, value); return this; }
    public String getStringExtra(String name) {
        Object value = extras.get(name);
        return value instanceof String ? (String) value : null;
    }
    public int getIntExtra(String name, int fallback) { return (Integer) extras.getOrDefault(name, fallback); }
    public long getLongExtra(String name, long fallback) { return (Long) extras.getOrDefault(name, fallback); }
    public boolean getBooleanExtra(String name, boolean fallback) { return (Boolean) extras.getOrDefault(name, fallback); }
    public Intent putExtra(String name, float value) { extras.put(name, value); return this; }
    public float getFloatExtra(String name, float fallback) { Object value = extras.get(name); return value instanceof Float x ? x : fallback; }
    public Intent putExtra(String name, double value) { extras.put(name, value); return this; }
    public double getDoubleExtra(String name, double fallback) { Object value = extras.get(name); return value instanceof Double x ? x : fallback; }
    public Intent putExtra(String name, byte[] value) { extras.put(name, value); return this; }
    public byte[] getByteArrayExtra(String name) { Object value = extras.get(name); return value instanceof byte[] x ? x : null; }
    public Intent putExtra(String name, String[] value) { extras.put(name, value); return this; }
    public String[] getStringArrayExtra(String name) { Object value = extras.get(name); return value instanceof String[] x ? x : null; }
    public Intent putExtra(String name, int[] value) { extras.put(name, value); return this; }
    public int[] getIntArrayExtra(String name) { Object value = extras.get(name); return value instanceof int[] x ? x : null; }
    public Intent putExtra(String name, long[] value) { extras.put(name, value); return this; }
    public long[] getLongArrayExtra(String name) { Object value = extras.get(name); return value instanceof long[] x ? x : null; }
    public boolean hasExtra(String name) { return extras.containsKey(name); }
    public int fixtureTypedListReads;
    public Intent putParcelableArrayListExtra(String key, java.util.ArrayList<? extends android.os.Parcelable> values) {
        extras.put(key, values);
        return this;
    }
    @SuppressWarnings("unchecked")
    public <T> java.util.ArrayList<T> getParcelableArrayListExtra(String key, Class<? extends T> expected) {
        fixtureTypedListReads++;
        if (!key.equals("android.intent.extra.STREAM") || expected != android.net.Uri.class)
            throw new AssertionError("wrong typed stream list");
        Object value = extras.get(key);
        return value instanceof java.util.ArrayList ? (java.util.ArrayList<T>) value : null;
    }
    public int fixtureTypedReads;
    public boolean fixtureThrowTyped, fixtureWrongTypedObject;
    @SuppressWarnings("unchecked")
    public <T> T getParcelableExtra(String name, Class<T> expected) {
        fixtureTypedReads++;
        if (!name.equals("android.intent.extra.STREAM") || expected != android.net.Uri.class)
            throw new AssertionError("not the known typed image URI request");
        if (fixtureThrowTyped) throw new IllegalStateException("fixture typed object failure");
        if (fixtureWrongTypedObject) return (T) new Object();
        Object value = extras.get(name);
        return expected.isInstance(value) ? expected.cast(value) : null;
    }
}
