// Verification-only ABI stub; no host or real notification system.
package android.app;
public final class Notification {
    public String channel, title, text;
    public int icon, visibility = -999;
    public boolean autoCancel;
    public PendingIntent contentIntent;
    public static final class Builder {
        private final Notification value = new Notification();
        public Builder(android.content.Context context, String channel) { value.channel=channel; }
        public Builder setSmallIcon(int icon) { value.icon=icon; return this; }
        public Builder setContentTitle(CharSequence title) { value.title=title.toString(); return this; }
        public Builder setContentText(CharSequence text) { value.text=text.toString(); return this; }
        public Builder setVisibility(int visibility) { value.visibility=visibility; return this; }
        public Builder setContentIntent(PendingIntent tap) { value.contentIntent=tap; return this; }
        public Builder setAutoCancel(boolean on) { value.autoCancel=on; return this; }
        public Notification build() { return value; }
    }
}
