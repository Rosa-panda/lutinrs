// Verification-only ABI stub. No host or Android network calls.
package android.net;
public final class ConnectivityManager {
    public int mode;
    public int registers, unregisters;
    public NetworkCallback expected, retained;
    public boolean throwAfterRegister, throwAfterUnregister;
    public static class NetworkCallback {}
    public void registerDefaultNetworkCallback(NetworkCallback callback) {
        if (retained != null || expected != callback) throw new AssertionError("wrong registration");
        retained = callback;
        registers++;
        if (throwAfterRegister) throw new IllegalStateException("register after effect");
    }
    public void unregisterNetworkCallback(NetworkCallback callback) {
        if (retained == null || retained != callback) throw new AssertionError("wrong unregister");
        retained = null;
        unregisters++;
        if (throwAfterUnregister) throw new IllegalStateException("unregister after effect");
    }
    public Network getActiveNetwork() { return mode == 1 ? null : new Network(); }
    public NetworkCapabilities getNetworkCapabilities(Network network) {
        if (network == null) throw new IllegalArgumentException("null network");
        return mode == 2 ? null : new NetworkCapabilities();
    }
}
