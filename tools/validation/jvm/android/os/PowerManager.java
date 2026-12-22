// Verification-only ABI stub; no host power / thermal readings.
package android.os;
public final class PowerManager {
    public boolean isPowerSaveMode() { return true; }
    public int getCurrentThermalStatus() { return 3; }
}
