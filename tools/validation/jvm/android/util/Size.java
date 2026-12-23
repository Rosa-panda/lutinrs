// Verification-only immutable size ABI.
package android.util;
public final class Size {
    private final int width;
    private final int height;
    public Size(int width, int height) { this.width = width; this.height = height; }
    public int getWidth() { return width; }
    public int getHeight() { return height; }
}
