// Verification-only filesystem capacity fixture. No host filesystem probe.
package android.os;
public final class StatFs {
    public StatFs(String path) {
        if (!path.startsWith("/fixture/")) throw new IllegalArgumentException("not an app fixture");
    }
    public long getAvailableBytes() { return 4294967296L; }
    public long getFreeBytes() { return 5368709120L; }
    public long getTotalBytes() { return 8589934592L; }
}
