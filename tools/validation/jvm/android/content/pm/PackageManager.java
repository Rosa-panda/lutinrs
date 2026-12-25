// Verification ABI stub only.
package android.content.pm;
public final class PackageManager {
    public PackageInfo getPackageInfo(String name, int flags) {
        if (!name.equals("dev.lutinrs.fixture") || flags != 0)
            throw new IllegalArgumentException("must query the app itself with zero flags");
        return new PackageInfo();
    }
    public ProviderInfo resolveContentProvider(String authority, int flags) {
        if (!authority.startsWith("dev.lutinrs.fixture.") || flags != 0x800)
            throw new AssertionError("foreign authority queried");
        if (authority.equals("dev.lutinrs.fixture.missing")) return null;
        ProviderInfo info = new ProviderInfo();
        info.packageName = authority.endsWith(".foreign") ? "dev.other" : "dev.lutinrs.fixture";
        info.authority = authority.endsWith(".wrongAlias")
                ? authority + "x" : "dev.lutinrs.fixture.alias;" + authority;
        info.enabled = !authority.endsWith(".disabled");
        info.exported = authority.endsWith(".exported");
        info.grantUriPermissions = !authority.endsWith(".nogrant");
        if (authority.endsWith(".pathOnly")) {
            info.uriPermissionPatterns = new android.os.PatternMatcher[] {new android.os.PatternMatcher()};
        }
        return info;
    }
    public ResolveInfo resolveService(android.content.Intent intent, int flags) {
        if (!"dev.lutinrs.fixture".equals(intent.targetPackage) || flags != 0) {
            throw new IllegalArgumentException("only exact own app Service resolution");
        }
        if (!"dev.lutinrs.fixture.PrivateWorker".equals(intent.targetClass)) return null;
        return new ResolveInfo(new ServiceInfo(intent.targetPackage, intent.targetClass, null, true, false));
    }
    public java.util.List<ResolveInfo> telecomServices = java.util.List.of();
    public int serviceQueries;
    public java.util.List<ResolveInfo> queryIntentServices(android.content.Intent intent, int flags) {
        if (!"android.telecom.ConnectionService".equals(intent.getAction())
                || !"dev.lutinrs.fixture".equals(intent.targetPackage) || flags != 0)
            throw new IllegalArgumentException("service query must stay within the app");
        serviceQueries++;
        return telecomServices;
    }
}
