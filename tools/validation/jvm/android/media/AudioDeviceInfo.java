// Opaque test route with synthetic audio profiles and no platform device data.
package android.media;
public final class AudioDeviceInfo {
    private final int id, type;
    private final boolean sink;
    private final java.util.List<AudioProfile> profiles;
    public AudioDeviceInfo(int id, int type) {
        this(id, type, true, java.util.List.of());
    }
    public AudioDeviceInfo(int id, int type, boolean sink, java.util.List<AudioProfile> profiles) {
        this.id = id; this.type = type; this.sink = sink; this.profiles = profiles;
    }
    public int getId() { return id; }
    public int getType() { return type; }
    public boolean isSink() { return sink; }
    public java.util.List<AudioProfile> getAudioProfiles() {
        if (!sink) throw new AssertionError("input profile must not be inspected");
        return profiles;
    }
}
