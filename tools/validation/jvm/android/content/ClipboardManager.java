// Verification-only in-memory clipboard ABI stub; not an OS clipboard.
package android.content;
public final class ClipboardManager {
    private ClipData clip;
    public void setPrimaryClip(ClipData value) { clip = value; }
    public ClipData getPrimaryClip() { return clip; }
}
