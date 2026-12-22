// Opaque fixture route with synthetic IDs, no device information.
package android.media;
public final class AudioDeviceInfo {
    private final int id, type;
    public AudioDeviceInfo(int id, int type) { this.id=id; this.type=type; }
    public int getId() { return id; }
    public int getType() { return type; }
}
