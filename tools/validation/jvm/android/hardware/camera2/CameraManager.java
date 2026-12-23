// Testing only. No camera is opened or enumerated.
package android.hardware.camera2;

public final class CameraManager {
    public boolean overflow;
    public int reads;
    public int catalogMode;
    public int catalogReads;
    public CameraCharacteristics getCameraCharacteristics(String id) {
        if (!id.equals("front")) throw new IllegalArgumentException("unknown test camera");
        catalogReads++;
        return new CameraCharacteristics(catalogMode);
    }
    public java.util.Set<java.util.Set<String>> getConcurrentCameraIds() {
        reads++;
        if (overflow) {
            var groups = new java.util.HashSet<java.util.Set<String>>();
            for (int i = 0; i <= 128; i++) groups.add(java.util.Set.of("stub-" + i, "shared"));
            return groups;
        }
        return java.util.Set.of(java.util.Set.of("front", "aux"),
                java.util.Set.of("rear", "aux"));
    }
}
