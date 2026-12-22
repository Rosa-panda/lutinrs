// Verification-only Activity ABI stub; this is not Android lifecycle behavior.
package android.app;
public class Activity extends android.content.Context {
    public android.content.Intent lastStarted;
    public void startActivity(android.content.Intent intent) { lastStarted = intent; }
    private final android.view.Window window = new android.view.Window();
    public android.view.Window getWindow() { return window; }
    public String[] requested;
    public int requestedCode = -1;
    public boolean shouldShowRequestPermissionRationale(String name) {
        return name.equals("dev.fixture.RATIONALE");
    }
    public void requestPermissions(String[] permissions, int requestCode) {
        requested = permissions.clone();
        requestedCode = requestCode;
    }
    private CharSequence title;
    private int orientation = -1;
    private boolean finishing;
    public boolean isFinishing() { return finishing; }
    public boolean isDestroyed() { return false; }
    public CharSequence getTitle() { return title; }
    public void setTitle(CharSequence title) { this.title = title; }
    public void finish() { finishing = true; }
    public boolean moveTaskToBack(boolean nonRoot) { return nonRoot; }
    public int getRequestedOrientation() { return orientation; }
    public void setRequestedOrientation(int orientation) { this.orientation = orientation; }
}
