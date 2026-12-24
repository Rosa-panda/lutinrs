// Verification-only app audio ownership. No platform audio or telephony.
package android.media;
public final class AudioManager {
    public boolean oversizeOutputProfile;
    public boolean sameKindProfileRoutes;
    public AudioDeviceInfo[] getDevices(int flags) {
        if (flags != 2) throw new AssertionError("expected outputs only");
        var a = new AudioProfile(2, 0, oversizeOutputProfile ? new int[129] : new int[]{48000},
                new int[]{12}, new int[0]);
        var b = new AudioProfile(2, 0, new int[]{44100}, new int[]{4}, new int[]{7});
        return new AudioDeviceInfo[]{
            new AudioDeviceInfo(11, 2, true, java.util.List.of(a, b)),
            new AudioDeviceInfo(12, 2, false, java.util.List.of()),
            new AudioDeviceInfo(13, 8, true, java.util.List.of())
        };
    }
    public interface OnCommunicationDeviceChangedListener { void onCommunicationDeviceChanged(AudioDeviceInfo info); }
    public OnCommunicationDeviceChangedListener routeListener;
    public void addOnCommunicationDeviceChangedListener(java.util.concurrent.Executor executor, OnCommunicationDeviceChangedListener listener) { if (executor==null || routeListener!=null) throw new AssertionError("bad listener"); routeListener=listener; operations.add("listen"); }
    public void removeOnCommunicationDeviceChangedListener(OnCommunicationDeviceChangedListener listener) { if (routeListener!=listener) throw new AssertionError("wrong route listener"); routeListener=null; operations.add("unlisten"); }
    public interface OnAudioFocusChangeListener { void onAudioFocusChange(int focus); }
    public int focusResult=1, requests, abandons, mode, selected=-1;
    public boolean failFirstAbandon;
    public boolean focusOnlyFixture, throwOnFocusOnlyRequest;
    private boolean returnUnmatchedRoute;
    public AudioFocusRequest active;
    public final java.util.List<String> operations = new java.util.ArrayList<>();
    public int requestAudioFocus(AudioFocusRequest request) {
        if (focusOnlyFixture) {
            if (request.gain != 1 || request.attributes.usage != 1 || request.attributes.content != 1
                    || !request.pauseOnDuck || !request.delayed || request.listener == null || request.handler == null)
                throw new AssertionError("wrong focus-only attributes");
            ++requests;
            operations.add("focus-only");
            active = request; // Android can keep its local listener even on refusal.
            if (throwOnFocusOnlyRequest) throw new SecurityException("fixture focus request");
            return focusResult;
        }
        if (request.gain != 2 || request.attributes.usage != 2 || request.attributes.content != 1
                || !request.pauseOnDuck || request.listener == null || request.handler == null)
            throw new AssertionError("wrong communication audio attributes");
        requests++;
        operations.add("focus");
        if (focusResult == 1 || focusResult == 2) active=request;
        return focusResult;
    }
    public int abandonAudioFocusRequest(AudioFocusRequest request) {
        if (request != active) throw new AssertionError("wrong focus identity");
        abandons++;
        operations.add("abandon");
        if (failFirstAbandon && abandons==1) return 0;
        active=null; return 1;
    }
    public void setMode(int mode) {
        if (mode != 0 && (mode != 3 || active == null)) throw new AssertionError("mode without focus");
        this.mode=mode; operations.add("mode"+mode);
    }
    public java.util.List<AudioDeviceInfo> getAvailableCommunicationDevices() {
        if (sameKindProfileRoutes) {
            return java.util.List.of(
                new AudioDeviceInfo(11, 2, true, java.util.List.of(
                    new AudioProfile(2, 0, new int[]{48000}, new int[]{12}, new int[0]))),
                new AudioDeviceInfo(12, 2, true, java.util.List.of(
                    new AudioProfile(2, 0, new int[]{44100}, new int[]{4}, new int[0])))
            );
        }
        return java.util.List.of(new AudioDeviceInfo(11, 1), new AudioDeviceInfo(12, 2));
    }
    public boolean setCommunicationDevice(AudioDeviceInfo route) {
        if (mode != 3 || route.getId() != 12) return false;
        selected=route.getId(); returnUnmatchedRoute=true; operations.add("route"); return true;
    }
    public AudioDeviceInfo getCommunicationDevice() {
        if (mode != 3) throw new AssertionError("observed route outside active app mode");
        if (returnUnmatchedRoute) {
            returnUnmatchedRoute=false;
            return new AudioDeviceInfo(99, 2);
        }
        return selected == 12 ? new AudioDeviceInfo(12, 2) : new AudioDeviceInfo(11, 1);
    }
    public void clearCommunicationDevice() { selected=-1; operations.add("clear"); }
}
