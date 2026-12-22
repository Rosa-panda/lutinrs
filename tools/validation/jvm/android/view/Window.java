// Verification-only Window ABI stub.
package android.view;
public final class Window {
    public boolean controllerAvailable = true;
    public int lastImeMask;
    public boolean showIme;
    public WindowInsetsController getInsetsController() { return !controllerAvailable ? null : new WindowInsetsController() {
        public void show(int mask) { lastImeMask = mask; showIme = true; }
        public void hide(int mask) { lastImeMask = mask; showIme = false; }
    }; }
    public int flags = 0x4000;
    private final View decor = new View();
    public void addFlags(int value) { flags |= value; }
    public void clearFlags(int value) { flags &= ~value; }
    public View getDecorView() { return decor; }
}
