// Verification ABI stub only.
package android.content.pm;
public final class PackageInfo {
    public int versionCode = 7;
    public String versionName = android.os.Build.VERSION.SDK_INT < 28 ? null : "版本🦀";
    public long getLongVersionCode() {
        if (android.os.Build.VERSION.SDK_INT < 28)
            throw new AssertionError("API 28 method called on legacy fixture");
        return 4_294_967_297L;
    }
}
