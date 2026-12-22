package android.telecom;
import android.content.ComponentName;
public final class PhoneAccountHandle {
    public final ComponentName component;
    public final String id;
    public PhoneAccountHandle(ComponentName component, String id) {
        this.component=component; this.id=id;
    }
}
