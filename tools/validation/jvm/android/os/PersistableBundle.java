// Verification-only clipboard ABI stub, not an Android OS object.
package android.os;
public final class PersistableBundle {
    private final java.util.Map<String, Boolean> booleans = new java.util.HashMap<>();
    public void putBoolean(String key, boolean value) { booleans.put(key, value); }
    public boolean getBoolean(String key) { return Boolean.TRUE.equals(booleans.get(key)); }
}
