// Verification-only CameraCharacteristics ABI.
package android.hardware.camera2;

import android.hardware.camera2.params.MandatoryStreamCombination;
import android.hardware.camera2.params.MandatoryStreamCombination.MandatoryStreamInformation;
import android.util.Size;
import java.util.List;

public final class CameraCharacteristics {
    public static final class Key<T> { private Key() {} }
    public static final Key<MandatoryStreamCombination[]> SCALER_MANDATORY_CONCURRENT_STREAM_COMBINATIONS = new Key<>();
    private final int mode;
    public CameraCharacteristics(int mode) { this.mode = mode; }

    @SuppressWarnings("unchecked")
    public <T> T get(Key<T> key) {
        if (key != SCALER_MANDATORY_CONCURRENT_STREAM_COMBINATIONS) throw new AssertionError("wrong key");
        if (mode == 0) return null;
        if (mode == 2) return (T)new MandatoryStreamCombination[33];
        if (mode == 5) return (T)new MandatoryStreamCombination[0];
        if (mode == 6) return (T)new MandatoryStreamCombination[] {null};
        if (mode == 7) return (T)new String[] {"incorrect raw return type"};
        Size small = new Size(640, 480);
        Size large = new Size(1920, 1080);
        var broad = new MandatoryStreamInformation(35, false, List.of(small, large));
        var narrow = new MandatoryStreamInformation(35, false, List.of(small));
        if (mode == 3) broad = new MandatoryStreamInformation(35, false, List.of(new Size(-1, 1)));
        if (mode == 4) {
            var many = new java.util.ArrayList<Size>();
            for (int i = 0; i < 257; i++) many.add(new Size(i + 1, i + 1));
            broad = new MandatoryStreamInformation(35, false, many);
        }
        if (mode == 8) {
            var row = new java.util.ArrayList<MandatoryStreamInformation>();
            for (int i = 0; i < 17; i++) row.add(broad);
            return (T)new MandatoryStreamCombination[] {new MandatoryStreamCombination(row)};
        }
        return (T)new MandatoryStreamCombination[] {
            new MandatoryStreamCombination(List.of(broad, narrow)),
            new MandatoryStreamCombination(List.of(new MandatoryStreamInformation(34, true, List.of(large)))),
        };
    }
}
