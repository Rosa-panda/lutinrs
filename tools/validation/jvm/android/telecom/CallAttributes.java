// Host CheckJNI fixture only.
package android.telecom;
import android.net.Uri;
public final class CallAttributes {
    public static final int AUDIO_CALL = 1;
    public final PhoneAccountHandle handle;
    public final int direction;
    public final int type;
    public final Uri address;
    private CallAttributes(Builder b) {
        handle=b.handle; direction=b.direction; type=b.type; address=b.address;
    }
    public static final class Builder {
        private final PhoneAccountHandle handle;
        private final int direction;
        private final Uri address;
        private int type;
        public Builder(PhoneAccountHandle handle, int direction, CharSequence label, Uri address) {
            this.handle=handle; this.direction=direction; this.address=address;
        }
        public Builder setCallType(int type) { this.type=type; return this; }
        public Builder setCallCapabilities(int capabilities) { return this; }
        public CallAttributes build() { return new CallAttributes(this); }
    }
}
