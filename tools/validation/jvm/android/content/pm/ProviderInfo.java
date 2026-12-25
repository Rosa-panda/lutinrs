// Verification-only manifest metadata, not a live provider.
package android.content.pm;
public final class ProviderInfo {
    public String packageName;
    public String authority;
    public boolean enabled;
    public boolean exported;
    public boolean grantUriPermissions;
    public android.os.PatternMatcher[] uriPermissionPatterns = new android.os.PatternMatcher[0];
}
