// Verification-only attributes.
package android.media;
public final class AudioAttributes {
    public int usage, content;
    public static final class Builder {
        private final AudioAttributes value = new AudioAttributes();
        public Builder setUsage(int usage) { value.usage=usage; return this; }
        public Builder setContentType(int content) { value.content=content; return this; }
        public AudioAttributes build() { return value; }
    }
}
