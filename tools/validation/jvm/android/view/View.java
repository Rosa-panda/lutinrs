// Verification-only View ABI stub.
package android.view;
public final class View {
    public boolean attached = true;
    public WindowInsets getRootWindowInsets() { return attached ? new WindowInsets() : null; }
    public int calls;
    public int last;
    public boolean performHapticFeedback(int feedback) {
        calls++;
        last = feedback;
        return feedback == 4;
    }
}
