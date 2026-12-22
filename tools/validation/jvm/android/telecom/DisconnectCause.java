// Host CheckJNI fixture only.
package android.telecom;
public final class DisconnectCause {
    public static final int LOCAL = 2;
    private final int code;
    public DisconnectCause(int code) { this.code = code; }
    public int getCode() { return code; }
}
