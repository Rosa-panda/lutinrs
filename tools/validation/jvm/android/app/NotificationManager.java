// Verification-only app-local manager.
package android.app;
public final class NotificationManager {
    public boolean enabled = true;
    public NotificationChannel channel;
    public Notification last;
    public int lastId, cancelled = -999, posts;
    public boolean areNotificationsEnabled() { return enabled; }
    public void createNotificationChannel(NotificationChannel value) { channel=value; }
    public void notify(int id, Notification value) { lastId=id; last=value; posts++; }
    public void cancel(int id) { cancelled=id; }
}
