// Verification-only Window ABI stub.
package android.view;
public final class Window {
    public int flags = 0x4000;
    private final View decor = new View();
    public void addFlags(int value) { flags |= value; }
    public void clearFlags(int value) { flags &= ~value; }
    public View getDecorView() { return decor; }
}
