// Verification fixture only: not packaged with the Android app.
public final class JniSmoke {
    private static native int bind(ClassLoader loader);
    private static native int missingClass();
    private static native int loadClass(ClassLoader loader, int mode) throws ClassNotFoundException;
    private static native int callback(int input);

    public static void main(String[] args) throws ClassNotFoundException {
        System.load(args[0]);
        ClassLoader own = JniSmoke.class.getClassLoader();
        if (loadClass(own, 0) != 0) throw new AssertionError("explicit loading failed");
        if (loadClass(new ClassLoader(own) {}, 1) != 0)
            throw new AssertionError("parent-provided class accepted");
        if (loadClass(own, 2) != 0) throw new AssertionError("bootstrap class accepted");
        if (loadClass(own, 3) != 0) throw new AssertionError("slash name accepted");
        try {
            loadClass(own, 4);
            throw new AssertionError("expected ClassNotFoundException");
        } catch (ClassNotFoundException expected) {
            // The direct loader must not clear Java exceptions.
        }
        if (bind(own) != 0) throw new AssertionError("reference or registration failed");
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
