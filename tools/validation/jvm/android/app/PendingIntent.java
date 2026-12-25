// Verification-only identity model; no real token or Activity dispatch.
package android.app;
import android.content.Context;
import android.content.Intent;
import java.util.HashMap;
import java.util.Map;
public final class PendingIntent {
    private static final Map<String, PendingIntent> fixture = new HashMap<>();
    public static int calls;
    public final int code, flags;
    public Intent intent;
    private PendingIntent(int code, int flags) { this.code = code; this.flags = flags; }
    public static PendingIntent getActivity(Context context, int code, Intent intent, int flags) {
        if (!context.getPackageName().equals(intent.targetPackage) || code == 0
                || intent.targetClass == null || flags != 0x4c000000
                || intent.getFlags() != 0x10000000)
            throw new AssertionError("invalid app activity tap envelope");
        calls++;
        String key = intent.targetPackage + ":" + intent.targetClass + ":" + code;
        PendingIntent token = fixture.get(key);
        if (token == null) {
            token = new PendingIntent(code, flags);
            fixture.put(key, token);
        }
        token.intent = new Intent(intent);
        return token;
    }
}
