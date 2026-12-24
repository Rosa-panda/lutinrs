// Verification-only app theme preference, not actual system settings.
package android.app;
public final class UiModeManager {
    public int appNightMode;
    public void setApplicationNightMode(int mode) { appNightMode=mode; }
    public float getContrast() { return 0.5f; }
}
