// Verification-only ABI stub.
package android.app;
public final class NotificationChannel {
    public final String id, label;
    public final int importance;
    public NotificationChannel(String id, CharSequence label, int importance) {
        this.id=id; this.label=label.toString(); this.importance=importance;
    }
}
