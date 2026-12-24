package android.media;
// CheckJNI fixture only. No framework AudioProfile constructor is required.
public final class AudioProfile {
    private final int format, encapsulation;
    private final int[] rates, positions, indexes;
    public AudioProfile(int format, int encapsulation, int[] rates, int[] positions, int[] indexes) {
        this.format = format; this.encapsulation = encapsulation; this.rates = rates;
        this.positions = positions; this.indexes = indexes;
    }
    public int getFormat() { return format; }
    public int getEncapsulationType() { return encapsulation; }
    public int[] getSampleRates() { return rates; }
    public int[] getChannelMasks() { return positions; }
    public int[] getChannelIndexMasks() { return indexes; }
}
