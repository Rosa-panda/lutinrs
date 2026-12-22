// Verification-only queue, no host or Android scheduler.
package android.os;
public final class Handler {
    private static final java.util.List<Entry> queue = new java.util.ArrayList<>();
    private record Entry(Handler owner, Runnable action, long delay) {}
    public Handler(Looper looper) { if (looper != Looper.getMainLooper()) throw new IllegalArgumentException("wrong looper"); }
    public boolean post(Runnable action) { return postDelayed(action, 0); }
    public boolean postDelayed(Runnable action, long delay) { queue.add(new Entry(this, action, delay)); return true; }
    public void removeCallbacks(Runnable action) { queue.removeIf(e -> e.owner == this && e.action == action); }
    public static long dispatch() {
        var copy = new java.util.ArrayList<>(queue);
        queue.clear();
        long delay = 0;
        for (Entry e : copy) { delay += e.delay; e.action.run(); }
        return delay;
    }
}
