// Verification-only logical network stand-in; never touches the network.
package android.net;
public final class Network {
    private final int fixtureIdentity;
    public Network() { this(0); }
    public Network(int identity) { fixtureIdentity = identity; }
    @Override public boolean equals(Object other) {
        return other instanceof Network && ((Network) other).fixtureIdentity == fixtureIdentity;
    }
    @Override public int hashCode() { return fixtureIdentity; }
}
