// Verification-only stream templates.
package android.hardware.camera2.params;

import android.util.Size;
import java.util.List;

public final class MandatoryStreamCombination {
    private final List<MandatoryStreamInformation> streams;
    public MandatoryStreamCombination(List<MandatoryStreamInformation> streams) { this.streams = streams; }
    public List<MandatoryStreamInformation> getStreamsInformation() { return streams; }

    public static final class MandatoryStreamInformation {
        private final int format;
        private final boolean input;
        private final List<Size> sizes;
        public MandatoryStreamInformation(int format, boolean input, List<Size> sizes) {
            this.format = format; this.input = input; this.sizes = sizes;
        }
        public int getFormat() { return format; }
        public boolean isInput() { return input; }
        public List<Size> getAvailableSizes() { return sizes; }
    }
}
