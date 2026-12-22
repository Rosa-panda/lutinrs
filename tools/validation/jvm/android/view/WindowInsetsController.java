// Verification-only ABI stub.
package android.view;
public interface WindowInsetsController {
    int getSystemBarsAppearance();
    void setSystemBarsAppearance(int appearance, int mask);
    void show(int mask);
    void hide(int mask);
}
