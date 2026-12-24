// Verification-only Looper API stub. Java fixture initializes the owner.
package android.os;
public final class Looper {
    private static final Looper MAIN = new Looper(Thread.currentThread());
    private final Thread owner;
    private Looper(Thread owner) { this.owner = owner; }
    public static Looper getMainLooper() { return MAIN; }
    public boolean isCurrentThread() { return Thread.currentThread() == owner; }
}
