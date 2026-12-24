// Verification-only focus request identity.
package android.media;
public final class AudioFocusRequest {
    public AudioAttributes attributes;
    public int gain;
    public boolean pauseOnDuck, delayed;
    public AudioManager.OnAudioFocusChangeListener listener;
    public android.os.Handler handler;
    public static final class Builder {
        private final AudioFocusRequest value = new AudioFocusRequest();
        public Builder(int gain) { value.gain=gain; }
        public Builder setAudioAttributes(AudioAttributes attributes) { value.attributes=attributes; return this; }
        public Builder setWillPauseWhenDucked(boolean enabled) { value.pauseOnDuck=enabled; return this; }
        public Builder setOnAudioFocusChangeListener(AudioManager.OnAudioFocusChangeListener listener, android.os.Handler handler) { value.listener=listener; value.handler=handler; return this; }
        public Builder setAcceptsDelayedFocusGain(boolean delayed) { value.delayed=delayed; return this; }
        public AudioFocusRequest build() { return value; }
    }
}
