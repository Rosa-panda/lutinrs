// Verification-only ABI stub, not actual Android layout.
package android.view;
import android.graphics.Insets;
public final class WindowInsets {
    public static final class Type {
        public static int systemBars() { return 7; }
        public static int displayCutout() { return 128; }
        public static int ime() { return 8; }
    }
    public Insets getInsets(int mask) {
        return switch(mask) {
            case 7 -> new Insets(0, 24, 0, 48);
            case 128 -> new Insets(10, 0, 0, 0);
            case 8 -> new Insets(0, 0, 0, 300);
            default -> throw new IllegalArgumentException("mask");
        };
    }
    public boolean isVisible(int mask) { return mask == 8; }
}
