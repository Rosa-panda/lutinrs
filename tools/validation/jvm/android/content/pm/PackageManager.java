// Verification ABI stub only.
package android.content.pm;
public final class PackageManager {
    public PackageInfo getPackageInfo(String name, int flags) {
        if (!name.equals("dev.lutinrs.fixture") || flags != 0)
            throw new IllegalArgumentException("must query the app itself with zero flags");
        return new PackageInfo();
    }
}
