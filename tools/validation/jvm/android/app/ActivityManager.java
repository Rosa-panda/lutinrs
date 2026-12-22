// Verification-only ABI stub; no host memory queries.
package android.app;
public final class ActivityManager {
    public int getMemoryClass() { return 128; }
    public int getLargeMemoryClass() { return 256; }
    public boolean isLowRamDevice() { return true; }
    public static final class MemoryInfo {
        public long availMem;
        public long totalMem;
        public long threshold;
        public boolean lowMemory;
    }
    public void getMemoryInfo(MemoryInfo out) {
        out.availMem = 357913941L;
        out.totalMem = 8589934592L;
        out.threshold = 536870912L;
        out.lowMemory = true;
    }
}
