// Verification-only View ABI stub.
package android.view;
public final class View {
    public int calls;
    public int last;
    public boolean performHapticFeedback(int feedback) {
        calls++;
        last = feedback;
        return feedback == 4;
    }
}
