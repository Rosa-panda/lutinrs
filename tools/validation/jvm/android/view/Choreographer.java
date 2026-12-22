// Verification-only callback queue, no real rendering or host scheduling.
package android.view;
public final class Choreographer {
    public interface FrameCallback { void doFrame(long frameTimeNanos); }
    private static final Choreographer INSTANCE = new Choreographer();
    private final java.util.List<FrameCallback> queued = new java.util.ArrayList<>();
    public static Choreographer getInstance() { return INSTANCE; }
    public void postFrameCallback(FrameCallback callback) { queued.add(callback); }
    public void removeFrameCallback(FrameCallback callback) { queued.removeIf(value -> value == callback); }
    public void dispatch(long time) {
        var copy = new java.util.ArrayList<>(queued);
        queued.clear();
        for (FrameCallback callback : copy) callback.doFrame(time);
    }
}
