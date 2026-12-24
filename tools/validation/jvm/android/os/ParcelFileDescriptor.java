// Verification-only: Rust owns the disposable actual fd in write fixtures.
package android.os;
public final class ParcelFileDescriptor {
    private int fd;
    private final int scenario;
    public int closes;
    public String error;
    public ParcelFileDescriptor(int fd, int scenario) { this.fd=fd; this.scenario=scenario; }
    public int detachFd() {
        if (scenario >= 0) throw new IllegalStateException("reliable writer must not detach");
        int result=fd; fd=-1; return result;
    }
    public int getFd() {
        if (scenario == 3) throw new IllegalStateException("getFd fixture failure");
        return fd;
    }
    public void close() {
        if (++closes != 1) throw new AssertionError("closed twice");
        if (scenario == 2 || scenario == 5) throw new IllegalStateException("close fixture failure");
    }
    public void closeWithError(String reason) {
        if (!reason.equals("Rust document write did not complete")) throw new AssertionError("unexpected failure text");
        error = reason;
        close();
    }
}
