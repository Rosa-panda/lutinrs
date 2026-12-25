// Verification-only literal matcher for Android's PatternMatcher descriptor.
package android.os;
public final class PatternMatcher {
    private final String path;
    public PatternMatcher() { this("/one"); }
    public PatternMatcher(String path) { this.path = path; }
    public boolean match(String value) { return path.equals(value); }
}
