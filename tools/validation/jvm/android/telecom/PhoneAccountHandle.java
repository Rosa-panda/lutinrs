package android.telecom;
import android.content.ComponentName;
public final class PhoneAccountHandle {
    public final ComponentName component;
    public final String id;
    public PhoneAccountHandle(ComponentName component, String id) {
        this.component=component; this.id=id;
    }
    @Override public boolean equals(Object other) {
        return other instanceof PhoneAccountHandle value
                && id.equals(value.id)
                && component.packageName.equals(value.component.packageName)
                && component.className.equals(value.component.className);
    }
    @Override public int hashCode() {
        return java.util.Objects.hash(component.packageName, component.className, id);
    }
}
