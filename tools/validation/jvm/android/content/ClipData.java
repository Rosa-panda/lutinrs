// Verification-only plain text clipboard ABI stub.
package android.content;
public final class ClipData {
    private final Item item;
    private ClipData(CharSequence value) { item = new Item(value); }
    public static ClipData newPlainText(CharSequence label, CharSequence text) { return new ClipData(text); }
    public static ClipData nonTextFixture() { return new ClipData(null); }
    public int getItemCount() { return 1; }
    public Item getItemAt(int index) {
        if (index != 0) throw new IndexOutOfBoundsException();
        return item;
    }
    public static final class Item {
        private final CharSequence text;
        Item(CharSequence text) { this.text = text; }
        public CharSequence getText() { return text; }
    }
}
