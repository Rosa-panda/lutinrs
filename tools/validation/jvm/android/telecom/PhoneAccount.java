// Host CheckJNI fixture only; there is no registerAccount operation.
package android.telecom;
public final class PhoneAccount {
    public static final class Builder {
        public Builder(PhoneAccountHandle handle, CharSequence label) {}
        public Builder setCapabilities(int caps) { return this; }
        public Builder addSupportedUriScheme(String scheme) { return this; }
        public PhoneAccount build() { return new PhoneAccount(); }
    }
}
