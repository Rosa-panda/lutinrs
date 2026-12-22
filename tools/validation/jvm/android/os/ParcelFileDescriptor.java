// Verification-only ownership transfer. Rust supplies a disposable Unix fd.
package android.os;
public final class ParcelFileDescriptor {
    private int fd;
    public ParcelFileDescriptor(int fd) { this.fd=fd; }
    public int detachFd() { int result=fd; fd=-1; return result; }
}
