// Verification-only in-memory clipboard ABI stub; not an OS clipboard.
package android.content;
public final class ClipboardManager {
    private ClipData clip;
    public void setPrimaryClip(ClipData value) { clip = value; }
    private ClipDescription description;
    private boolean descriptionOnly;
    private boolean failDescription;
    public ClipData getPrimaryClip() {
        if (descriptionOnly) throw new AssertionError("metadata path read payload");
        return clip;
    }
    public void descriptionFixture(ClipDescription value, boolean fail) {
        description = value;
        failDescription = fail;
        descriptionOnly = true;
    }
    public ClipDescription getPrimaryClipDescription() {
        if (failDescription) throw new IllegalStateException("description fixture error");
        return description;
    }
}
