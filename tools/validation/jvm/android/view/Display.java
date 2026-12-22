// Verification-only synthetic mode, no host display query.
package android.view;
public final class Display {
    public float getRefreshRate() { return 59.94f; }
    public int getRotation() { return 1; }
    public Mode getMode() { return new Mode(); }
    public static final class Mode {
        public int getPhysicalWidth() { return 1080; }
        public int getPhysicalHeight() { return 2400; }
        public float getRefreshRate() { return 120.0f; }
    }
}
