// Host CheckJNI interface fixture only.
package android.os;
public interface OutcomeReceiver<R, E extends Throwable> {
    void onResult(R value);
    default void onError(E error) {}
}
