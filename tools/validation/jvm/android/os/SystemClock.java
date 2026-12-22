// Verification-only clock constants, not real host time.
package android.os;
public final class SystemClock {
    public static long elapsedRealtimeNanos() { return 9876543210123L; }
    public static long uptimeMillis() { return 9876543L; }
    public static long currentThreadTimeMillis() { return 2147483666L; }
}
