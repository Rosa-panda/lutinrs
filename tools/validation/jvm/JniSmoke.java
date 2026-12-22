// Verification fixture only: not packaged with the Android app.
public final class JniSmoke {
    private static native int bind();
    private static native int missingClass();
    private static native int callback(int input);

    public static void main(String[] args) {
        System.load(args[0]);
        if (bind() != 0) throw new AssertionError("reference or registration failed");
        if (callback(41) != 42) throw new AssertionError("callback not registered");
        try {
            missingClass();
            throw new AssertionError("missing Java exception");
        } catch (NoClassDefFoundError expected) {
            if (callback(9) != 10) throw new AssertionError("callback stopped working");
        }
        System.out.println("Direct JNI smoke passed");
    }
}
