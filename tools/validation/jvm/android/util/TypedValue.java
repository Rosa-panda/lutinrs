// Verification ABI stub only; distinctive value proves the native call delegates.
package android.util;
public final class TypedValue {
    public static float applyDimension(int unit, float value, DisplayMetrics metrics) {
        if (unit != 2) throw new IllegalArgumentException("expected SP unit");
        return value * metrics.density + 0.75f;
    }
}
