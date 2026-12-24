// Host CheckJNI fake only. No Android Service is bound.
package android.content.pm;
public final class ServiceInfo extends ComponentInfo {
    public String permission;
    public ServiceInfo(String packageName, String name, String permission,
            boolean enabled, boolean exported) {
        this.packageName = packageName;
        this.name = name;
        this.permission = permission;
        this.enabled = enabled;
        this.exported = exported;
    }
}
