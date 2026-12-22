// Verification-only Toast ABI stub.
package android.widget;
public final class Toast {
    public static String shownText;
    public static int shownLength;
    private final String text;
    private final int length;
    private Toast(CharSequence text, int length) { this.text = text.toString(); this.length = length; }
    public static Toast makeText(android.content.Context context, CharSequence text, int length) {
        if (length != 0 && length != 1) throw new IllegalArgumentException("Toast length");
        return new Toast(text, length);
    }
    public void show() { shownText = text; shownLength = length; }
}
