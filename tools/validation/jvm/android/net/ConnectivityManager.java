// Verification-only ABI stub. No host or Android network calls.
package android.net;
public final class ConnectivityManager {
    public int mode;
    public Network getActiveNetwork() { return mode == 1 ? null : new Network(); }
    public NetworkCapabilities getNetworkCapabilities(Network network) {
        if (network == null) throw new IllegalArgumentException("null network");
        return mode == 2 ? null : new NetworkCapabilities();
    }
}
