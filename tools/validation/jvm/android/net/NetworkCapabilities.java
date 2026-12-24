// Verification-only synthetic capability flags.
package android.net;
public final class NetworkCapabilities {
    public boolean hasCapability(int cap) { return cap == 12 || cap == 16; }
}
