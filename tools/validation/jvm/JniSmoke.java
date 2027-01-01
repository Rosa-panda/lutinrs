// Verification fixture only: not packaged with the Android app.
public final class JniSmoke {
    private static native int bind(ClassLoader loader);
    private static native int missingClass();
    private static native int normalizePlatformRefs();
    private static native int privateServiceContract(android.content.Context context,
            android.content.ServiceConnection connection, int mode);
    private static native int loadClass(ClassLoader loader, int mode) throws ClassNotFoundException;
    private static native int callback(int input);
    private static native java.nio.ByteBuffer buffer(boolean empty);
    private static native Stateless allocStateless();
    private static native int vmThreads();
    private static native int vmGlobalClass(boolean throwing);
    private static native int parentIdentity(ClassLoader parent, ClassLoader different, ClassLoader platformParent);
    private static native int readInt(boolean wrongType);
    private static native int powerInfo(android.content.Context context, boolean modern);
    private static native void networkRegistration(android.content.Context context, Object callback, int mode);
    private static native boolean networkPayload(Object caps);
    private static native void networkTracker(android.net.Network first, android.net.Network equal,
            android.net.Network replacement, android.net.NetworkCapabilities flags);
    private static native int connectivity(android.content.Context context, int expected);
    private static native int storageCapacity(android.content.Context context);
    private static native int clockInfo();
    private static native int memoryInfo(android.content.Context context);
    private static native int preferences(android.content.Context context, boolean wrongType);
    private static native int appDisplay(android.content.Context context, boolean modern);
    private static native int appTheme(android.content.Context context, boolean modern);
    private static native int appLocales(android.content.Context context, boolean modern);
    private static native int appInfo(android.content.Context context, boolean legacy);
    private static native int externalPaths(android.content.Context context);
    private static native int metrics(android.content.Context context);
    private static native int configuration(android.content.Context context);
    private static native int windowInsetsMissing(android.app.Activity activity);
    private static native int sharesheet(android.app.Activity activity);
    private static native int attachmentSharesheet(android.app.Activity activity, boolean launch);
    private static native int dialer(android.app.Activity activity, boolean prefill);
    private static native int notifications(android.app.Activity activity, boolean available);
    private static native int notificationTap(android.app.Activity activity, int code, int note, boolean enabled);
    private static native int appAudioFocusFixture(android.content.Context context, int scenario);
    private static native int communicationAudioFixture(android.content.Context context, int mode,
            android.media.AudioDeviceInfo exact, android.media.AudioDeviceInfo stale);
    private static int communicationAudio(android.content.Context context, int mode) {
        return communicationAudioFixture(context, mode,
                new android.media.AudioDeviceInfo(12, 2), new android.media.AudioDeviceInfo(99, 2));
    }
    private static native int longArrayRegion(long[] values, Object wrong);
    private static native int intArrayRegion(int[] values, Object wrong);
    private static native int shortArrayRegion(short[] values, Object wrong);
    private static native int charArrayRegion(char[] values, Object wrong);
    private static native int booleanArrayRegion(boolean[] values, Object wrong);
    private static native int localIntArray(int[] values, Object wrong);
    private static native int floatBitsRegion(float[] values, Object wrong);
    private static native int doubleBitsRegion(double[] values, Object wrong);
    private static native int voipCallId(Object control, boolean throwing);
    private static native int voipControl(
            android.telecom.CallControl control, java.util.concurrent.Executor executor,
            android.os.OutcomeReceiver<Void, android.telecom.CallException> activation,
            android.os.OutcomeReceiver<Void, android.telecom.CallException> hold, boolean throwing);
    private static native int voipEndpointList(Object list, int mode);
    private static native int voipAccountReported(android.content.Context context);
    private static native int voipBinding(android.content.Context context, int mode);
    private static native int voipSubmitAdmission(android.app.Activity activity,
            java.util.concurrent.Executor executor,
            android.os.OutcomeReceiver<android.telecom.CallControl, android.telecom.CallException> receiver,
            android.telecom.CallControlCallback handshakes, android.telecom.CallEventCallback events,
            android.telecom.CallEventCallback otherEvents, android.telecom.CallControl suppliedControl,
            boolean throwing);
    private static native int voipAdmission(android.telecom.CallControl control,
            android.os.OutcomeReceiver<android.telecom.CallControl, android.telecom.CallException> receiver,
            android.os.OutcomeReceiver<android.telecom.CallControl, android.telecom.CallException> other,
            android.telecom.CallException error, boolean accepted);
    private static native int voipTypedFailure(android.telecom.CallControl control,
            java.util.concurrent.Executor executor, android.os.OutcomeReceiver<Void, android.telecom.CallException> receiver,
            android.telecom.CallException exception, Object routeList, int code, boolean route);
    private static native int voipAudioAnswer(
            android.telecom.CallControl control, java.util.concurrent.Executor executor,
            android.os.OutcomeReceiver<Void, android.telecom.CallException> receiver,
            android.os.OutcomeReceiver<Void, android.telecom.CallException> other);
    private static native int voipDisconnect(
            android.telecom.CallControl control, java.util.concurrent.Executor executor,
            android.os.OutcomeReceiver<Void, android.telecom.CallException> receiver,
            android.os.OutcomeReceiver<Void, android.telecom.CallException> other);
    private static native int voipRouteRequest(
            android.telecom.CallControl control, java.util.concurrent.Executor executor,
            Object initial, Object replacement,
            android.os.OutcomeReceiver<Void, android.telecom.CallException> first,
            android.os.OutcomeReceiver<Void, android.telecom.CallException> second,
            android.os.OutcomeReceiver<Void, android.telecom.CallException> third);
    private static native int voipRouteCatalog(Object initial, Object replacement, Object invalid, Object empty,
            android.telecom.CallEndpoint second, android.telecom.CallEndpoint report,
            android.telecom.CallEndpoint unknown, Object duplicate, android.telecom.CallEndpoint mismatched);
    private static native int voipAck(java.util.function.Consumer<Boolean> callback, int mode);
    public static final class RouteFixture implements android.media.AudioManager.OnCommunicationDeviceChangedListener { public void onCommunicationDeviceChanged(android.media.AudioDeviceInfo device) {} }
    public static final class FocusFixture implements android.media.AudioManager.OnAudioFocusChangeListener {
        public void onAudioFocusChange(int focus) {}
    }
    private static native int handlerRequests();
    private static native int frameRequests();
    public static final class HandlerFixture implements Runnable { static int calls; public void run(){ calls++; } }
    public static final class FrameFixture implements android.view.Choreographer.FrameCallback {
        static int calls;
        static long last;
        public void doFrame(long frameTime) { calls++; last=frameTime; }
    }
    private static native int permissionResults(String[] names, int[] results, int mode);
    private static native int activityThread(android.app.Activity activity);
    private static native int pendingPermissionRequest(android.app.Activity activity);
    private static native int clipboard(android.app.Activity activity, boolean nonText);
    private static native int clipboardBudget(android.app.Activity activity, int budget, boolean fits);
    private static native int copySensitiveClipboard(android.app.Activity activity, boolean expectFailure);

    private static final class CountedClipText implements CharSequence {
        final String data = "A界🦀";
        final int advertisedLength;
        int conversions;
        CountedClipText(int advertisedLength) { this.advertisedLength = advertisedLength; }
        @Override public int length() { return advertisedLength; }
        @Override public char charAt(int i) { return data.charAt(i); }
        @Override public CharSequence subSequence(int start, int end) { return data.subSequence(start, end); }
        @Override public String toString() { conversions++; return data; }
    }
    private static native long clipboardImageOffer(android.app.Activity activity);
    private static native int privateShareProvider(android.app.Activity activity);
    private static native int clipboardImagePaste(android.app.Activity activity, long expectedTime);
    private static native int incomingImageShare(android.content.Intent intent);
    private static native int boundedIntentCaption(android.content.Intent intent, int maxUnits);
    private static native int incomingImageShares(android.content.Intent intent);
    private static native int incomingImageClip(android.content.Intent intent);
    private static native int cameraConcurrentStreams(android.content.Context context, int scenario);
    private static native int cameraPair(android.content.Context context, int scenario);
    private static native int incomingDialFixture(android.content.Intent intent, int scenario);
    private static native int documentRequest(android.app.Activity activity, boolean create);
    private static native int makeSyntheticFd();
    private static native int selectedFd(android.content.Context context, android.content.Intent result);
    private static native int audioOutputProfiles(android.content.Context context, int mode);
    private static native int selectedDocumentSize(android.content.Context context, android.content.Intent data, int scenario);
    private static native int persistedDocumentRead(android.content.Context context, android.content.Intent data, int scenario);
    private static native int documentResult(android.content.Intent data, int mode);
    private static native int writeCreated(android.content.Context context, android.content.Intent data, int fd, int scenario);
    private static native int readAppResult(android.content.Intent result);
    private static native int appResult(android.app.Activity activity, boolean ownCaller);
    private static native int appIntents(android.app.Activity activity);
    static final int LEVEL = 42;
    static final long WRONG = 1;
    private static int constructions;
    static final class Stateless {
        Stateless() { constructions++; }
    }
    private static native int constructLoader(ClassLoader parent, boolean fail);
    static final class FixtureLoader extends ClassLoader {
        FixtureLoader(java.nio.ByteBuffer payload, ClassLoader parent) {
            super(parent);
            if (payload.remaining() != 1 || payload.get() != 42)
                throw new AssertionError("constructor argument corrupted");
        }
    }
    static final class RejectingLoader extends ClassLoader {
        RejectingLoader(java.nio.ByteBuffer payload, ClassLoader parent) {
            super(parent);
            throw new IllegalStateException("fixture rejection");
        }
    }

    private static native int extras(ExtraFixture target, boolean throwsJava);
    private static native int metadata(ExtraFixture target, boolean throwsJava);
    private static native int primitives(ExtraFixture target, int mode);
    static final class ExtraFixture {
        String getAction() { return "fixture.action"; }
        String getDataString() { return "fixture:雪🦀" + (char) 0; }
        String getType() { return null; }
        String emptyText() { return ""; }
        String invalidText() { return String.valueOf((char) 0xd800); }
        String throwingText() { throw new IllegalStateException("metadata fixture"); }
        boolean getBooleanExtra(String key, boolean fallback) {
            if (key.equals("throw")) throw new IllegalStateException("boolean fixture");
            if (key.equals("yes")) return true;
            if (key.equals("no")) return false;
            return fallback;
        }
        boolean hasExtra(String key) {
            return key.equals("yes") || key.equals("no") || key.equals("long") || key.equals("null");
        }
        long getLongExtra(String key, long fallback) {
            if (key.equals("throw")) throw new IllegalStateException("long fixture");
            return key.equals("long") ? -9876543210123L : fallback;
        }
        int getIntExtra(String key, int fallback) {
            return key.equals("int") ? -27 : fallback;
        }
        String getStringExtra(String key) {
            if (key.equals("名字" + (char) 0 + "🦀")) return "雪" + (char) 0 + "🦀";
            if (key.equals("empty")) return "";
            if (key.equals("bad")) return String.valueOf((char) 0xd800);
            if (key.equals("throw")) throw new IllegalStateException("fixture");
            return null;
        }
    }

    private static native int resourceValues(ResourceFixture target, int mode);
    static final class ResourceFixture {
        String getString(int id) {
            if (id == -1) throw new IllegalArgumentException("string resource");
            return id == 7 ? "文字🦀" : "";
        }
        int getColor(int id) {
            if (id == -1) throw new IllegalArgumentException("color resource");
            return 0xff123456;
        }
        int getDimensionPixelSize(int id) { return id == 7 ? 19 : -3; }
    }

    private static native int storage(DirectoryFixture target, boolean throwing);
    static final class DirectoryFixture {
        java.io.File getFilesDir() { return new java.io.File("/fixture/文件"); }
        java.io.File getCacheDir() { return new java.io.File("/fixture/cache"); }
        java.io.File getNoBackupFilesDir() { return new java.io.File("/fixture/no_backup"); }
        java.io.File getCodeCacheDir() { return new java.io.File("/fixture/code_cache"); }
        java.io.File getDataDir() { return new java.io.File("/fixture"); }
        String getPackageName() { return "dev.lutinrs.fixture"; }
        java.io.File noDirectory() { return null; }
        java.io.File invalidDirectory() {
            return new java.io.File("/fixture") {
                @Override public String getAbsolutePath() { return "/fixture/" + (char) 0; }
            };
        }
        java.io.File relativeDirectory() {
            return new java.io.File("/fixture") {
                @Override public String getAbsolutePath() { return "relative"; }
            };
        }
        java.io.File throwingDirectory() { throw new IllegalStateException("storage fixture"); }
    }

    public static void main(String[] args) throws ClassNotFoundException {
        System.load(args[0]);
        DirectoryFixture directories = new DirectoryFixture();
        if (storage(directories, false) != 0) throw new AssertionError("directory mismatch");
        try {
            storage(directories, true);
            throw new AssertionError("directory exception not preserved");
        } catch (IllegalStateException expected) {
            if (!expected.getMessage().equals("storage fixture")) throw expected;
        }

        ExtraFixture extras = new ExtraFixture();
        if (extras(extras, false) != 0) throw new AssertionError("intent value mismatch");
        try {
            extras(extras, true);
            throw new AssertionError("missing Java exception from intent getter");
        } catch (IllegalStateException expected) {
            if (!expected.getMessage().equals("fixture")) throw expected;
        }

        if (metadata(extras, false) != 0) throw new AssertionError("metadata mismatch");
        try {
            metadata(extras, true);
            throw new AssertionError("metadata exception not preserved");
        } catch (IllegalStateException expected) {
            if (!expected.getMessage().equals("metadata fixture")) throw expected;
        }

        if (primitives(extras, 0) != 0) throw new AssertionError("primitive extras mismatch");
        for (int mode = 1; mode <= 2; mode++) {
            try {
                primitives(extras, mode);
                throw new AssertionError("primitive exception not preserved");
            } catch (IllegalStateException expected) {
                if (!expected.getMessage().equals(mode == 1 ? "boolean fixture" : "long fixture"))
                    throw expected;
            }
        }

        ResourceFixture resources = new ResourceFixture();
        if (resourceValues(resources, 0) != 0) throw new AssertionError("resource values mismatch");
        for (int mode = 1; mode <= 2; mode++) {
            try {
                resourceValues(resources, mode);
                throw new AssertionError("resource exception not preserved");
            } catch (IllegalArgumentException expected) {
                if (!expected.getMessage().equals(mode == 1 ? "string resource" : "color resource"))
                    throw expected;
            }
        }

        android.content.Context prefsContext = new android.content.Context();
        if (preferences(prefsContext, false) != 0) throw new AssertionError("preference signatures mismatch");
        try {
            preferences(prefsContext, true);
            throw new AssertionError("preference wrong-type exception not preserved");
        } catch (ClassCastException expected) {
            // Host stub exercise: the direct JNI bridge must preserve the exception.
        }

        android.os.Build.VERSION.SDK_INT = 26;
        if (powerInfo(prefsContext, false) != 0) throw new AssertionError("legacy power info mismatch");
        if (appDisplay(prefsContext, false) != 0) throw new AssertionError("legacy display availability");
        if (appTheme(prefsContext, false) != 0 || prefsContext.uiMode.appNightMode != 0) throw new AssertionError("legacy theme request");
        if (appLocales(prefsContext, false) != 0) throw new AssertionError("legacy locale availability");
        if (appInfo(prefsContext, true) != 0) throw new AssertionError("legacy package version mismatch");
        android.os.Build.VERSION.SDK_INT = 35;
        if (powerInfo(prefsContext, true) != 0) throw new AssertionError("modern power info mismatch");
        if (appDisplay(prefsContext, true) != 0) throw new AssertionError("app display ABI mismatch");
        if (appTheme(prefsContext, true) != 0 || prefsContext.uiMode.appNightMode != 2) throw new AssertionError("modern theme request");
        if (appLocales(prefsContext, true) != 0) throw new AssertionError("app locale ABI mismatch");
        if (appInfo(prefsContext, false) != 0) throw new AssertionError("modern package version mismatch");

        if (connectivity(prefsContext, 0) != 0) throw new AssertionError("permission unavailable");
        prefsContext.allowNetworkState = true;
        if (connectivity(prefsContext, 1) != 0) throw new AssertionError("default network");
        prefsContext.connectivity.mode = 1;
        if (connectivity(prefsContext, 2) != 0) throw new AssertionError("no default network");
        prefsContext.connectivity.mode = 2;
        if (connectivity(prefsContext, 3) != 0) throw new AssertionError("missing capabilities");
        var networkContext = new android.content.Context();
        var owner = networkContext.connectivity;
        var callback = new android.net.ConnectivityManager.NetworkCallback();
        owner.expected = callback;
        networkRegistration(networkContext, callback, 0);
        networkContext.allowNetworkState = true;
        networkRegistration(networkContext, new Object(), 1);
        if (owner.registers != 0 || owner.unregisters != 0) throw new AssertionError("unexpected dispatch");
        networkRegistration(networkContext, callback, 2);
        if (owner.retained != null || owner.registers != 1 || owner.unregisters != 1)
            throw new AssertionError("cross-thread object retention");
        callback = new android.net.ConnectivityManager.NetworkCallback();
        owner.expected = callback;
        owner.throwAfterRegister = true;
        networkRegistration(networkContext, callback, 3);
        if (owner.retained != null || owner.registers != 2 || owner.unregisters != 2)
            throw new AssertionError("uncertain registration cleanup");
        callback = new android.net.ConnectivityManager.NetworkCallback();
        owner.expected = callback;
        owner.throwAfterRegister = false;
        owner.throwAfterUnregister = true;
        try {
            networkRegistration(networkContext, callback, 4);
            throw new AssertionError("unregister exception swallowed");
        } catch (IllegalStateException expected) {
            if (!expected.getMessage().equals("unregister after effect")) throw expected;
        }
        if (owner.retained != null || owner.registers != 3 || owner.unregisters != 3)
            throw new AssertionError("uncertain unregister duplicate");
        networkTracker(new android.net.Network(101), new android.net.Network(101),
                new android.net.Network(201), new android.net.NetworkCapabilities());
        if (!networkPayload(new android.net.NetworkCapabilities()) || networkPayload(new Object()))
            throw new AssertionError("callback payload verification");
        if (storageCapacity(prefsContext) != 0) throw new AssertionError("app filesystem capacity mismatch");
        if (clockInfo() != 0) throw new AssertionError("clock getter ABI mismatch");
        if (memoryInfo(prefsContext) != 0) throw new AssertionError("memory info signatures mismatch");
        if (metrics(prefsContext) != 0) throw new AssertionError("resource metric signatures mismatch");

        if (configuration(prefsContext) != 0) throw new AssertionError("resource configuration mismatch");

        android.os.Looper.getMainLooper(); // Initialize stub on the Java main thread.
        android.app.Activity fixtureActivity = new android.app.Activity();
        if (activityThread(fixtureActivity) != 0)
            throw new AssertionError("main-thread guard or Activity ABI mismatch");
        if (fixtureActivity.getWindow().flags != 0x4000
                || fixtureActivity.getWindow().appearance != (0x40 | 16)
                || fixtureActivity.getWindow().fits
                || fixtureActivity.getWindow().lastImeMask != 8
                || fixtureActivity.getWindow().showIme
                || fixtureActivity.getWindow().getDecorView().calls != 2
                || fixtureActivity.getWindow().getDecorView().last != 0
                || !"提示🦀".equals(android.widget.Toast.shownText)
                || android.widget.Toast.shownLength != 1
                || fixtureActivity.requestedCode != 17
                || !java.util.Arrays.equals(fixtureActivity.requested,
                    new String[]{"dev.fixture.ONE", "dev.fixture.TWO"}))
            throw new AssertionError("UI interaction ABI mismatch");

        android.app.Activity pendingActivity = new android.app.Activity();
        if (pendingPermissionRequest(pendingActivity) != 0
                || pendingActivity.requestedCode != Integer.MAX_VALUE
                || !java.util.Arrays.equals(pendingActivity.requested,
                    new String[]{"dev.fixture.TWO", "dev.fixture.ONE"}))
            throw new AssertionError("validated permission request lost order or the full code");

        fixtureActivity.getWindow().controllerAvailable = false;
        fixtureActivity.getWindow().getDecorView().attached = false;
        if (windowInsetsMissing(fixtureActivity) != 0) throw new AssertionError("detached insets mismatch");
        android.app.Activity notice = new android.app.Activity();
        if (notifications(notice, false) != 0 || notice.notifications.posts != 0)
            throw new AssertionError("denied notification must not send");
        notice.allowNotifications = true;
        notice.notifications.enabled = false;
        if (notifications(notice, false) != 0 || notice.notifications.posts != 0)
            throw new AssertionError("disabled notification must not send");
        notice.notifications.enabled = true;
        if (notifications(notice, true) != 0 || notice.notifications.posts != 1
                || notice.notifications.lastId != 17 || notice.notifications.cancelled != 17
                || !notice.notifications.channel.id.equals("fixture")
                || notice.notifications.channel.importance != 2
                || !notice.notifications.channel.label.equals("Fixture")
                || !notice.notifications.last.channel.equals("fixture")
                || !notice.notifications.last.title.equals("标题")
                || !notice.notifications.last.text.equals("内容🦀")
                || notice.notifications.last.icon != 123 || notice.notifications.last.visibility != 0)
            throw new AssertionError("notification API mismatch");
        android.app.Activity tapContext = new android.app.Activity();
        if (notificationTap(tapContext, 41, 10, false) != 0
                || tapContext.notifications.posts != 0 || android.app.PendingIntent.calls != 0)
            throw new AssertionError("denied notification made a launch token");
        tapContext.allowNotifications = true;
        tapContext.notifications.enabled = true;
        if (notificationTap(tapContext, 41, 11, true) != 0)
            throw new AssertionError("first Activity tap not attached");
        android.app.PendingIntent firstTap = tapContext.notifications.last.contentIntent;
        if (firstTap == null || firstTap.code != 41
                || !Integer.valueOf(11).equals(firstTap.intent.fixtureExtra("session"))
                || !tapContext.notifications.last.autoCancel)
            throw new AssertionError("wrong first tap identity");
        if (notificationTap(tapContext, 42, 12, true) != 0)
            throw new AssertionError("second Activity tap not attached");
        android.app.PendingIntent otherTap = tapContext.notifications.last.contentIntent;
        if (otherTap == null || otherTap == firstTap || otherTap.code != 42)
            throw new AssertionError("different session shared a token");
        if (notificationTap(tapContext, 41, 13, true) != 0
                || tapContext.notifications.last.contentIntent != firstTap
                || !Integer.valueOf(13).equals(firstTap.intent.fixtureExtra("session"))
                || !Integer.valueOf(12).equals(otherTap.intent.fixtureExtra("session")))
            throw new AssertionError("same-ID replacement corrupted tap identity or extras");
        if (permissionResults(new String[]{"dev.fixture.ONE", "dev.fixture.TWO"}, new int[]{0,-1}, 0) != 0
                || permissionResults(new String[]{}, new int[]{}, 1) != 0
                || permissionResults(new String[]{"dev.fixture.ONE"}, new int[]{}, 2) != 0
                || permissionResults(new String[]{"dev.fixture.ONE", "dev.fixture.TWO"}, new int[]{0,-1}, 3) != 0
                || permissionResults(new String[]{null}, new int[]{0}, 2) != 0
                || permissionResults(new String[]{"dev.fixture.ONE"}, new int[]{-1}, 4) != 0
                || permissionResults(new String[]{}, new int[]{}, 5) != 0
                || permissionResults(new String[]{}, new int[]{}, 6) != 0
                || permissionResults(new String[]{"dev.fixture.ONE"}, new int[]{}, 7) != 0)
            throw new AssertionError("permission callback result ABI mismatch");
        if (externalPaths(prefsContext) != 0) throw new AssertionError("external app paths mismatch");

        android.app.Activity clipboardActivity = new android.app.Activity();
        if (clipboard(clipboardActivity, false) != 0)
            throw new AssertionError("plain clipboard ABI mismatch");
        ((android.content.ClipboardManager) clipboardActivity.getSystemService("clipboard"))
            .setPrimaryClip(android.content.ClipData.nonTextFixture());
        if (clipboard(clipboardActivity, true) != 0)
            throw new AssertionError("non-text clipboard not ignored");
        android.content.ClipboardManager metadataClipboard =
            (android.content.ClipboardManager) clipboardActivity.getSystemService("clipboard");
        CountedClipText measured = new CountedClipText(4);
        metadataClipboard.setPrimaryClip(android.content.ClipData.newPlainText("fixture", measured));
        if (clipboardBudget(clipboardActivity, 3, false) != 0 || measured.conversions != 0
                || clipboardBudget(clipboardActivity, 4, true) != 0 || measured.conversions != 1)
            throw new AssertionError("clipboard length was not checked before conversion");
        CountedClipText inaccurate = new CountedClipText(3);
        metadataClipboard.setPrimaryClip(android.content.ClipData.newPlainText("fixture", inaccurate));
        if (clipboardBudget(clipboardActivity, 3, false) != 0 || inaccurate.conversions != 1)
            throw new AssertionError("converted clipboard text did not undergo exact final length check");
        if (copySensitiveClipboard(clipboardActivity, false) != 0)
            throw new AssertionError("sensitive clipboard copy failed");
        android.content.ClipData previousClip = metadataClipboard.getPrimaryClip();
        if (previousClip.getDescription().fixtureExtras() == null
                || !previousClip.getDescription().fixtureExtras().getBoolean("android.content.extra.IS_SENSITIVE")
                || !"synthetic".contentEquals(previousClip.getItemAt(0).getText()))
            throw new AssertionError("clipboard hint or text mismatch");
        android.content.ClipDescription.FAIL_SET_EXTRAS = true;
        try {
            copySensitiveClipboard(clipboardActivity, true);
            throw new AssertionError("clipboard metadata exception did not escape");
        } catch (IllegalStateException expected) {
            if (!"synthetic clipboard metadata failure".equals(expected.getMessage())) throw expected;
        } finally {
            android.content.ClipDescription.FAIL_SET_EXTRAS = false;
        }
        if (metadataClipboard.getPrimaryClip() != previousClip)
            throw new AssertionError("metadata failure published a different clipboard");
        metadataClipboard.descriptionFixture(null, false);
        if (clipboardImageOffer(clipboardActivity) != -1)
            throw new AssertionError("absent clipboard description");
        metadataClipboard.descriptionFixture(new android.content.ClipDescription("text/plain", 123), false);
        if (clipboardImageOffer(clipboardActivity) != -1)
            throw new AssertionError("clipboard MIME mismatch");
        metadataClipboard.descriptionFixture(new android.content.ClipDescription("image/png", 0), false);
        if (clipboardImageOffer(clipboardActivity) != 0)
            throw new AssertionError("clipboard zero timestamp");
        metadataClipboard.descriptionFixture(new android.content.ClipDescription("image/webp", 1760000000123L), false);
        if (clipboardImageOffer(clipboardActivity) != 1760000000123L)
            throw new AssertionError("clipboard timestamp narrowed");
        metadataClipboard.descriptionFixture(null, true);
        try {
            clipboardImageOffer(clipboardActivity);
            throw new AssertionError("clipboard exception swallowed");
        } catch (IllegalStateException expected) {
            if (!"description fixture error".equals(expected.getMessage())) throw expected;
        }


        android.app.Activity attachment = new android.app.Activity();
        if (attachmentSharesheet(attachment, false) != 0 || attachment.lastStarted != null)
            throw new AssertionError("refused attachment still launched an activity");
        if (attachmentSharesheet(attachment, true) != 0 || attachment.lastStarted == null)
            throw new AssertionError("attachment chooser did not prepare");
        android.content.Intent attachmentChooser = attachment.lastStarted;
        android.content.Intent attachmentIntent = attachmentChooser.chooserPayload;
        android.net.Uri attachmentUri = android.net.Uri.parse("content://dev.lutinrs.fixture.pathOnly/%6fne");
        if (!"android.intent.action.CHOOSER".equals(attachmentChooser.getAction())
                || attachmentIntent == null || !"android.intent.action.SEND".equals(attachmentIntent.getAction())
                || !"image/png".equals(attachmentIntent.getType())
                || attachmentChooser.getFlags() != 1 || attachmentIntent.getFlags() != 1
                || attachmentIntent.targetPackage != null || attachmentIntent.targetClass != null
                || !attachmentUri.equals(attachmentIntent.fixtureExtra("android.intent.extra.STREAM"))
                || attachmentIntent.clipData == null || attachmentIntent.clipData.getItemCount() != 1
                || attachmentChooser.clipData != attachmentIntent.clipData
                || !attachmentUri.equals(attachmentIntent.clipData.getItemAt(0).getUri()))
            throw new AssertionError("attachment chooser read flag, target or URI shape");

        android.app.Activity pasteActivity = new android.app.Activity();
        if (privateShareProvider(pasteActivity) != 0)
            throw new AssertionError("private share provider preflight");
        android.content.ClipboardManager pasteClipboard =
            (android.content.ClipboardManager) pasteActivity.getSystemService("clipboard");
        if (clipboardImagePaste(pasteActivity, 0) != 0)
            throw new AssertionError("missing primary clip");
        pasteClipboard.setPrimaryClip(android.content.ClipData.uriFixture(
            "image/webp", 81, "content://dev.lutinrs.fixture/synthetic%20image", false));
        if (clipboardImagePaste(pasteActivity, 81) != 2)
            throw new AssertionError("exact synthetic URI not returned");
        pasteClipboard.setPrimaryClip(android.content.ClipData.uriFixture(
            "image/webp", 82, "content://dev.lutinrs.fixture/replaced", true));
        if (clipboardImagePaste(pasteActivity, 81) != 1)
            throw new AssertionError("stale offered copy time not rejected before item access");
        pasteClipboard.setPrimaryClip(android.content.ClipData.uriFixture(
            "image/webp", 0, "content://dev.lutinrs.fixture/unknown", true));
        if (clipboardImagePaste(pasteActivity, 81) != 1)
            throw new AssertionError("missing timestamp accepted in place of known copy time");
        pasteClipboard.setPrimaryClip(android.content.ClipData.uriFixture(
            "text/plain", 81, "content://dev.lutinrs.fixture/not-image", true));
        if (clipboardImagePaste(pasteActivity, 81) != 0)
            throw new AssertionError("wrong current MIME not rejected before item access");
        for (String invalid : new String[] {null, "file:///private/fixture", "content:///missing-authority"}) {
            pasteClipboard.setPrimaryClip(android.content.ClipData.uriFixture("image/png", 81, invalid, false));
            if (clipboardImagePaste(pasteActivity, 0) != 0)
                throw new AssertionError("invalid URI not rejected");
        }
        pasteClipboard.setPrimaryClip(android.content.ClipData.uriFixture(
            "image/png", 81, "content://dev.lutinrs.fixture/" + "a".repeat(4096), false));
        if (clipboardImagePaste(pasteActivity, 0) != 3)
            throw new AssertionError("oversized URI not rejected");

        final String streamKey = "android.intent.extra.STREAM";
        final String sendImage = "android.intent.action.SEND";
        android.content.Intent incoming = new android.content.Intent(sendImage).setType("image/png");
        if (incomingImageShare(incoming) != 2 || incoming.fixtureTypedReads != 0)
            throw new AssertionError("missing stream invoked typed getter");
        incoming.putExtra(streamKey, android.net.Uri.parse("content://fixture.shared/%F0%9F%A6%80"));
        if (incomingImageShare(incoming) != 5 || incoming.fixtureTypedReads != 1)
            throw new AssertionError("typed content URI not returned");
        android.os.Build.VERSION.SDK_INT = 33;
        try {
            if (incomingImageShare(incoming) != 1 || incoming.fixtureTypedReads != 1)
                throw new AssertionError("legacy Android attempted typed read");
        } finally {
            android.os.Build.VERSION.SDK_INT = 35;
        }
        if (incomingImageShare(new android.content.Intent(sendImage).setType("text/plain")) != 0
                || incomingImageShare(new android.content.Intent("android.intent.action.SEND_MULTIPLE").setType("image/png")) != 0)
            throw new AssertionError("non-image/single contract accepted");
        incoming.putExtra(streamKey, "content://fixture.shared/wrong-type");
        if (incomingImageShare(incoming) != 3)
            throw new AssertionError("present wrong stream mixed with absent");
        incoming.fixtureWrongTypedObject = true;
        if (incomingImageShare(incoming) != 3)
            throw new AssertionError("independent Uri instance check missing");
        incoming.fixtureWrongTypedObject = false;
        incoming.putExtra(streamKey, android.net.Uri.parse("file:///private/not-an-image"));
        if (incomingImageShare(incoming) != 3)
            throw new AssertionError("non-content stream accepted");
        incoming.putExtra(streamKey, android.net.Uri.parse("content://fixture.shared/" + "x".repeat(4096)));
        if (incomingImageShare(incoming) != 4)
            throw new AssertionError("over-budget URI read through");
        incoming.fixtureThrowTyped = true;
        try {
            incomingImageShare(incoming);
            throw new AssertionError("typed getter throwable was swallowed");
        } catch (IllegalStateException expected) {
            if (!"fixture typed object failure".equals(expected.getMessage())) throw expected;
        }

        android.content.Intent batch = new android.content.Intent("android.intent.action.SEND_MULTIPLE")
                .setType("image/*");
        if (incomingImageShares(batch) != 2 || batch.fixtureTypedListReads != 0)
            throw new AssertionError("missing multi-stream list");
        java.util.ArrayList<android.os.Parcelable> items = new java.util.ArrayList<>();
        android.net.Uri firstShared = android.net.Uri.parse("content://fixture.shared/one");
        android.net.Uri otherShared = android.net.Uri.parse("content://fixture.shared/two");
        items.add(firstShared);
        items.add(otherShared);
        items.add(firstShared);
        batch.putParcelableArrayListExtra(streamKey, items);
        if (incomingImageShares(batch) != 5)
            throw new AssertionError("multi-stream duplicates or original order lost");
        items.set(1, null);
        if (incomingImageShares(batch) != 3)
            throw new AssertionError("null multi-stream item accepted");
        items.clear();
        if (incomingImageShares(batch) != 3)
            throw new AssertionError("empty multi-stream list accepted");
        for (int k = 0; k < 9; k++) items.add(firstShared);
        if (incomingImageShares(batch) != 4)
            throw new AssertionError("over-count multi-stream list accepted");
        items.clear();
        for (int k = 0; k < 5; k++)
            items.add(android.net.Uri.parse("content://fixture.shared/" + "a".repeat(4000)));
        if (incomingImageShares(batch) != 4)
            throw new AssertionError("total UTF-16 budget ignored");
        items.clear();
        items.add(firstShared);
        items.add(new android.os.Parcelable() {});
        if (incomingImageShares(batch) != 3)
            throw new AssertionError("foreign Parcelable in typed list accepted");

        android.content.Intent caption = new android.content.Intent("android.intent.action.SEND");
        if (boundedIntentCaption(caption, 0) != 0)
            throw new AssertionError("missing caption not distinguished");
        caption.putExtra("android.intent.extra.TEXT", "");
        if (boundedIntentCaption(caption, 0) != 1)
            throw new AssertionError("empty caption rejected at zero budget");
        caption.putExtra("android.intent.extra.TEXT", "图🦀");
        if (boundedIntentCaption(caption, 2) != 2 || boundedIntentCaption(caption, 3) != 3)
            throw new AssertionError("caption limit counted Unicode scalars rather than UTF-16 units");
        caption.putExtra("android.intent.extra.TEXT", 101);
        if (boundedIntentCaption(caption, 100) != 0)
            throw new AssertionError("non-string caption was coerced");

        android.content.Intent clipFallback = new android.content.Intent("android.intent.action.SEND_MULTIPLE").setType("image/*");
        if (incomingImageClip(clipFallback) != 2)
            throw new AssertionError("missing incoming ClipData not distinguished");
        clipFallback.setClipData(android.content.ClipData.fixtureUriList(firstShared, otherShared, firstShared));
        if (incomingImageClip(clipFallback) != 5)
            throw new AssertionError("ClipData URI order changed");
        int readsBeforeExplicit = clipFallback.fixtureClipReads;
        clipFallback.putExtra(streamKey, "malformed explicit extra");
        if (incomingImageClip(clipFallback) != 1 || clipFallback.fixtureClipReads != readsBeforeExplicit)
            throw new AssertionError("fallback ran despite present stream");
        android.content.Intent singleClip = new android.content.Intent(sendImage).setType("image/*");
        singleClip.setClipData(android.content.ClipData.fixtureUriList(firstShared, otherShared));
        if (incomingImageClip(singleClip) != 3)
            throw new AssertionError("single SEND accepted multiple clip items");
        android.content.Intent badClip = new android.content.Intent("android.intent.action.SEND_MULTIPLE").setType("image/*");
        badClip.setClipData(android.content.ClipData.fixtureUriList(firstShared, null));
        if (incomingImageClip(badClip) != 3)
            throw new AssertionError("missing URI returned partial result");

        if (appIntents(fixtureActivity) != 0
                || !fixtureActivity.lastBroadcast.targetPackage.equals("dev.lutinrs.fixture")
                || !fixtureActivity.lastBroadcast.targetClass.equals("dev.lutinrs.fixture.Receiver")
                || !fixtureActivity.lastStarted.targetClass.equals("dev.lutinrs.fixture.Detail"))
            throw new AssertionError("app-local Intent routing mismatch");

        android.app.Activity resultActivity = new android.app.Activity();
        if (appResult(resultActivity, false) != 0 || resultActivity.resultCode != -99)
            throw new AssertionError("missing caller must not receive result");
        resultActivity.callingPackage = "other.fixture";
        if (appResult(resultActivity, false) != 0 || resultActivity.resultCode != -99)
            throw new AssertionError("foreign caller must not receive result");
        resultActivity.callingPackage = "dev.lutinrs.fixture";
        if (appResult(resultActivity, true) != 0 || resultActivity.resultCode != -1
                || resultActivity.requestCode != 37
                || !resultActivity.resultData.getStringExtra("value").equals("app-only"))
            throw new AssertionError("own app Activity result mismatch");
        if (readAppResult(resultActivity.resultData) != 0) throw new AssertionError("Activity result borrow mismatch");
        android.app.Activity audioProfiles = new android.app.Activity();
        if (audioOutputProfiles(audioProfiles, 0) != 0) throw new AssertionError("output profile projection");
        audioProfiles.audio.oversizeOutputProfile = true;
        if (audioOutputProfiles(audioProfiles, 1) != 0) throw new AssertionError("output profile bound");
        int savedSdk = android.os.Build.VERSION.SDK_INT;
        try {
            android.os.Build.VERSION.SDK_INT = 30;
            if (audioOutputProfiles(audioProfiles, 2) != 0) throw new AssertionError("output profile API gate");
        } finally {
            android.os.Build.VERSION.SDK_INT = savedSdk;
        }
        android.content.Context pairFixture = new android.content.Context();
        if (cameraPair(pairFixture, 0) != 0 || pairFixture.camera.reads != 4)
            throw new AssertionError("camera membership crossed group boundaries");
        int originalSdkForPair = android.os.Build.VERSION.SDK_INT;
        android.os.Build.VERSION.SDK_INT = 29;
        if (cameraPair(pairFixture, 1) != 0 || pairFixture.camera.reads != 4)
            throw new AssertionError("pre-30 pair queried service");
        android.os.Build.VERSION.SDK_INT = originalSdkForPair;
        pairFixture.provideCamera = false;
        if (cameraPair(pairFixture, 2) != 0 || pairFixture.camera.reads != 4)
            throw new AssertionError("missing camera service read");
        pairFixture.provideCamera = true;
        pairFixture.camera.overflow = true;
        if (cameraPair(pairFixture, 3) != 0 || pairFixture.camera.reads != 5)
            throw new AssertionError("camera pair scan unbounded");
        var catalogFixture = new android.content.Context();
        for (int scenario = 0; scenario <= 8; ++scenario) {
            catalogFixture.camera.catalogMode = scenario;
            if (cameraConcurrentStreams(catalogFixture, scenario) != 0)
                throw new AssertionError("invalid concurrent stream catalog resolution " + scenario);
        }
        catalogFixture.camera.catalogMode = 0;
        int originalCatalogSdk = android.os.Build.VERSION.SDK_INT;
        android.os.Build.VERSION.SDK_INT = 29;
        if (cameraConcurrentStreams(catalogFixture, 9) != 0 || catalogFixture.camera.catalogReads != 9)
            throw new AssertionError("unexpected pre-30 catalog lookup");
        android.os.Build.VERSION.SDK_INT = originalCatalogSdk;
        catalogFixture.provideCamera = false;
        if (cameraConcurrentStreams(catalogFixture, 10) != 0 || catalogFixture.camera.catalogReads != 9)
            throw new AssertionError("unexpected missing camera service access");
        catalogFixture.provideCamera = true;
        if (cameraConcurrentStreams(catalogFixture, 11) != 0)
            throw new AssertionError("catalog query did not preserve the platform error");
        for (int scenario = 0; scenario <= 4; ++scenario) {
            var focusContext = new android.content.Context();
            focusContext.audio.focusOnlyFixture = true;
            focusContext.audio.focusResult = scenario == 1 ? 0 : scenario == 2 ? 2 : 1;
            focusContext.audio.failFirstAbandon = scenario == 2;
            focusContext.audio.throwOnFocusOnlyRequest = scenario == 4;
            int prior = android.os.Build.VERSION.SDK_INT;
            if (scenario == 3) android.os.Build.VERSION.SDK_INT = 25;
            try {
                if (appAudioFocusFixture(focusContext, scenario) != 0)
                    throw new AssertionError("focus-only request state mismatch " + scenario);
            } finally {
                android.os.Build.VERSION.SDK_INT = prior;
            }
            if (focusContext.audio.requests != (scenario == 3 ? 0 : 1)
                    || focusContext.audio.abandons != (scenario == 3 ? 0 : scenario == 2 ? 2 : 1)
                    || focusContext.audio.mode != 0 || focusContext.audio.selected != -1
                    || focusContext.audio.active != null)
                throw new AssertionError("focus-only request touched route/mode or leaked request");
        }
        String[] dialFixtureUris = { "tel:%2B12025550123", "tel:2025550123", null, "tel:2025550123",
                "tel:*%2306%23", "tel:2025550123#", "tel://2025550123", "tel:%252B12025550123",
                "content://fixture/2025550123", "tel:" + new String(new char[96]).replace('\0', '1'),
                "tel:2025550123;ext=12", "tel:%00" };
        for (int scenario = 0; scenario < dialFixtureUris.length; ++scenario) {
            android.net.Uri data = dialFixtureUris[scenario] == null ? null : android.net.Uri.parse(dialFixtureUris[scenario]);
            android.content.Intent dial = new android.content.Intent(
                    scenario == 3 ? "android.intent.action.CALL" : "android.intent.action.DIAL", data);
            if (incomingDialFixture(dial, scenario) != 0)
                throw new IllegalStateException("incoming dial classification " + scenario);
        }
        android.app.Activity document = new android.app.Activity();
        if (documentRequest(document, false) != 0 || document.requestCode != 31
                || !document.lastStarted.getAction().equals("android.intent.action.OPEN_DOCUMENT")
                || !document.lastStarted.getType().equals("image/*")
                || document.lastStarted.targetPackage != null
                || !document.lastStarted.category.equals("android.intent.category.OPENABLE"))
            throw new AssertionError("open picker ABI mismatch");
        if (documentRequest(document, true) != 0 || document.requestCode != 32
                || !document.lastStarted.getAction().equals("android.intent.action.CREATE_DOCUMENT")
                || !document.lastStarted.getStringExtra("android.intent.extra.TITLE").equals("工作.txt")
                || document.lastStarted.targetPackage != null)
            throw new AssertionError("create picker ABI mismatch");
        android.content.Intent docResult = new android.content.Intent();
        docResult.syntheticData = "content://fixture/doc/1";
        if (documentResult(docResult, 0) != 0 || documentResult(docResult, 1) != 0 || documentResult(docResult, 2) != 0)
            throw new AssertionError("picker result mismatch");
        int[] offeredGrantFlags = {0x43, 0x01, 0x42, 0x41, 0x41, 0xc1, 0x41, 0x41};
        for (int scenario = 0; scenario < offeredGrantFlags.length; ++scenario) {
            var persistedResult = new android.content.Intent();
            persistedResult.syntheticFlags = offeredGrantFlags[scenario];
            persistedResult.syntheticData = scenario == 7 ? "file:///not-content" : "content://fixture/doc/1";
            var grantFixture = document.getContentResolver();
            grantFixture.denyPersist = scenario == 6;
            if (persistedDocumentRead(document, persistedResult, scenario) != 0)
                throw new AssertionError("read persist fixture mismatch " + scenario);
        }
        if (document.getContentResolver().takes != 1 || document.getContentResolver().releases != 1)
            throw new AssertionError("unexpected implicit grant mutation");
        for (int scenario = 0; scenario <= 10; scenario++) {
            var metadata = document.getContentResolver();
            metadata.sizeScenario = scenario;
            int before = metadata.cursorCloses;
            try {
                if (selectedDocumentSize(document, docResult, scenario) != 0 || scenario == 4 || scenario == 9)
                    throw new AssertionError("unexpected selected document size outcome " + scenario);
            } catch (IllegalStateException primary) {
                if (scenario != 4 || !"primary size read".equals(primary.getMessage())) throw primary;
            } catch (IllegalArgumentException close) {
                if (scenario != 9 || !"cursor close".equals(close.getMessage())) throw close;
            }
            if (metadata.cursorCloses != before + (scenario == 8 ? 0 : 1))
                throw new AssertionError("metadata cursor close count " + scenario);
        }
        document.setSyntheticFd(makeSyntheticFd());
        if (selectedFd(document, docResult) != 0) throw new AssertionError("selected document fd mismatch");
        var saveResult = new android.content.Intent();
        saveResult.syntheticData = "content://fixture/new/1";
        var resolver = document.getContentResolver();
        for (int scenario = 0; scenario <= 5; scenario++) {
            int fd = makeSyntheticFd();
            document.setSyntheticFd(fd);
            resolver.writeScenario = scenario;
            resolver.lastWrite = null;
            if (writeCreated(document, saveResult, fd, scenario) != 0)
                throw new AssertionError("created document write mismatch");
            if (scenario == 4) {
                if (resolver.lastWrite != null) throw new AssertionError("null writer contract mismatch");
            } else {
                var handle = resolver.lastWrite;
                boolean failed = scenario == 1 || scenario == 3 || scenario == 5;
                if (handle == null || handle.closes != 1 || (handle.error != null) != failed)
                    throw new AssertionError("created document close contract mismatch");
            }
        }
        docResult.syntheticData = "file:///not-a-user-content-uri";
        if (documentResult(docResult, 3) != 0) throw new AssertionError("non-content picker result accepted");
        android.app.Activity dial = new android.app.Activity();
        if (dialer(dial, false) != 0
                || !"android.intent.action.DIAL".equals(dial.lastStarted.getAction())
                || dial.lastStarted.targetPackage != null || dial.lastStarted.getData() != null)
            throw new AssertionError("dialer launch without prefill");
        if (dialer(dial, true) != 0
                || !"android.intent.action.DIAL".equals(dial.lastStarted.getAction())
                || dial.lastStarted.targetPackage != null
                || !"tel".equals(dial.lastStarted.getData().getScheme())
                || !"+12025550123".equals(dial.lastStarted.getData().getSchemeSpecificPart()))
            throw new AssertionError("dialer launch with synthetic prefill");
        android.app.Activity sharing = new android.app.Activity();
        if (sharesheet(sharing) != 0 || !sharing.lastStarted.getAction().equals("android.intent.action.CHOOSER")
                || sharing.lastStarted.targetPackage != null
                || sharing.lastStarted.chooserPayload.targetPackage != null
                || !sharing.lastStarted.chooserPayload.getAction().equals("android.intent.action.SEND")
                || !sharing.lastStarted.chooserPayload.getType().equals("text/plain")
                || !sharing.lastStarted.chooserPayload.getStringExtra("android.intent.extra.TEXT").equals("分享🦀"))
            throw new AssertionError("user chooser ABI mismatch");
        android.content.Context audioContext = new android.content.Context();
        if (communicationAudio(audioContext, 0) != 0 || audioContext.audio.requests != 0)
            throw new AssertionError("audio permission guard mismatch");
        audioContext.allowAudioSettings = true;
        audioContext.audio.focusResult = 0;
        if (communicationAudio(audioContext, 1) != 0 || audioContext.audio.mode != 0 || audioContext.audio.abandons != 0)
            throw new AssertionError("focus denial altered audio mode");
        audioContext.audio.focusResult = 1;
        if (communicationAudio(audioContext, 2) != 0 || audioContext.audio.active != null || audioContext.audio.mode != 0 || audioContext.audio.selected != -1 || audioContext.audio.routeListener != null
                || !audioContext.audio.operations.equals(java.util.List.of("focus","focus","mode3","listen","route","unlisten","clear","mode0","abandon","focus","mode3","listen","unlisten","mode0","abandon")))
            throw new AssertionError("communication lifecycle order mismatch: "+audioContext.audio.operations);
        android.content.Context routeProfileContext = new android.content.Context();
        routeProfileContext.allowAudioSettings = true;
        routeProfileContext.audio.sameKindProfileRoutes = true;
        if (communicationAudio(routeProfileContext, 99) != 0
                || routeProfileContext.audio.requests != 0 || routeProfileContext.audio.selected != -1
                || routeProfileContext.audio.mode != 0)
            throw new AssertionError("exact route profiles must be read-only");
        android.content.Context retryContext = new android.content.Context();
        retryContext.allowAudioSettings = true;
        retryContext.audio.failFirstAbandon = true;
        if (communicationAudio(retryContext, 3) != 0 || retryContext.audio.abandons != 2 || retryContext.audio.active != null)
            throw new AssertionError("focus cleanup retry mismatch");
        java.util.ArrayList<Boolean> callbackResults = new java.util.ArrayList<>();
        var idControl = new android.telecom.CallControl();
        if (voipCallId(idControl, false) != 0 || idControl.idReads != 1)
            throw new AssertionError("own VoIP ID should only be read for the matching live session");
        var failingIdControl = new android.telecom.CallControl();
        failingIdControl.throwOnReadId = true;
        try {
            voipCallId(failingIdControl, true);
            throw new AssertionError("CallControl ID exception disappeared");
        } catch (IllegalArgumentException expected) {
            if (!"synthetic ID failure".equals(expected.getMessage()) || failingIdControl.idReads != 1) throw expected;
        }
        var control = new android.telecom.CallControl();
        var results = new java.util.ArrayList<Boolean>();
        android.os.OutcomeReceiver<Void, android.telecom.CallException> onActive =
                value -> results.add(true);
        android.os.OutcomeReceiver<Void, android.telecom.CallException> onHold =
                new android.os.OutcomeReceiver<>() {
                    public void onResult(Void value) { results.add(true); }
                    public void onError(android.telecom.CallException e) { results.add(false); }
                };
        if (voipControl(control, Runnable::run, onActive, onHold, false) != 0
                || control.activeRequests != 1 || control.inactiveRequests != 1
                || !results.equals(java.util.List.of(true, false)))
            throw new AssertionError("own VoIP exact submission/outcome");
        var brokenControl = new android.telecom.CallControl();
        brokenControl.throwAfterRequest = true;
        try {
            voipControl(brokenControl, Runnable::run, value -> {}, value -> {}, true);
            throw new AssertionError("CallControl submission error disappeared");
        } catch (IllegalStateException expected) {
            if (!"synthetic submission failure".equals(expected.getMessage())
                    || brokenControl.activeRequests != 1 || brokenControl.inactiveRequests != 0)
                throw expected;
        }
        var speaker = new android.telecom.CallEndpoint(4);
        var speakerAgain = new android.telecom.CallEndpoint(4);
        var future = new android.telecom.CallEndpoint(99);
        var bindingContext = new android.content.Context();
        var manager = bindingContext.ownPackageManager;
        final String ownedPackage = "dev.lutinrs.fixture", bindingClass = ownedPackage + ".OwnConnection";
        final String signaturePermission = "android.permission.BIND_TELECOM_CONNECTION_SERVICE";
        var registrationContext = new android.content.Context();
        var registrationManager = registrationContext.ownTelecom;
        if (voipAccountReported(registrationContext) != 2 || registrationManager.ownAccountQueries != 0)
            throw new AssertionError("unguarded own account lookup");
        registrationContext.allowOwnCalls = true;
        if (voipAccountReported(registrationContext) != 0)
            throw new AssertionError("empty list must not imply a match");
        registrationManager.ownAccounts = java.util.List.of(new android.telecom.PhoneAccountHandle(
                new android.content.ComponentName("dev.lutinrs.fixture", "dev.lutinrs.fixture"), "wrong-id"));
        if (voipAccountReported(registrationContext) != 0)
            throw new AssertionError("wrong prepared handle matched");
        registrationManager.ownAccounts = java.util.List.of(new android.telecom.PhoneAccountHandle(
                new android.content.ComponentName("dev.lutinrs.fixture", "dev.lutinrs.fixture"), "fixture"));
        if (voipAccountReported(registrationContext) != 1 || registrationManager.ownAccountQueries != 3)
            throw new AssertionError("equivalent but distinct own handle did not match");
        if (voipBinding(bindingContext, 0) != 0 || manager.serviceQueries != 0)
            throw new AssertionError("permission denial queried services");
        bindingContext.allowOwnCalls = true;
        if (voipBinding(bindingContext, 1) != 0 || manager.serviceQueries != 0)
            throw new AssertionError("foreign class queried services");
        if (voipBinding(bindingContext, 2) != 0) throw new AssertionError("missing binding service");
        var protectedEntry = new android.content.pm.ResolveInfo(new android.content.pm.ServiceInfo(
                ownedPackage, bindingClass, signaturePermission, true, true));
        manager.telecomServices = java.util.List.of(protectedEntry);
        if (voipBinding(bindingContext, 3) != 0) throw new AssertionError("protected binding service");
        manager.telecomServices = java.util.List.of(new android.content.pm.ResolveInfo(
                new android.content.pm.ServiceInfo(ownedPackage, bindingClass, null, true, true)));
        if (voipBinding(bindingContext, 4) != 0) throw new AssertionError("unprotected binding service");
        manager.telecomServices = java.util.List.of(new android.content.pm.ResolveInfo(
                new android.content.pm.ServiceInfo(ownedPackage, bindingClass, signaturePermission, true, false)));
        if (voipBinding(bindingContext, 5) != 0) throw new AssertionError("unexported binding service");
        manager.telecomServices = java.util.List.of(protectedEntry, protectedEntry);
        if (voipBinding(bindingContext, 6) != 0) throw new AssertionError("duplicated binding result");
        manager.telecomServices = java.util.List.of(new android.content.pm.ResolveInfo(
                new android.content.pm.ServiceInfo("dev.other", bindingClass, signaturePermission, true, true)));
        if (voipBinding(bindingContext, 6) != 0) throw new AssertionError("foreign binding result");
        manager.telecomServices = java.util.List.of(new android.content.pm.ResolveInfo(
                new android.content.pm.ServiceInfo(ownedPackage, ownedPackage + ".NotConnection", signaturePermission, true, true)));
        if (voipBinding(bindingContext, 7) != 0) throw new AssertionError("class not an Android ConnectionService");

        var callActivity = new android.app.Activity();
        callActivity.allowOwnCalls = true;
        callActivity.ownPackageManager.telecomServices = java.util.List.of(protectedEntry);
        java.util.concurrent.Executor callExecutor = Runnable::run;
        android.os.OutcomeReceiver<android.telecom.CallControl, android.telecom.CallException> callResult =
                value -> { throw new AssertionError("admission recorder never completes automatically"); };
        android.telecom.CallControlCallback controlCallbacks = new android.telecom.CallControlCallback() {};
        android.telecom.CallEventCallback eventCallbacks = new android.telecom.CallEventCallback() {};
        var unrelatedEvents = new android.telecom.CallEventCallback() {};
        var syntheticControl = new android.telecom.CallControl();
        if (voipSubmitAdmission(callActivity, callExecutor, callResult, controlCallbacks,
                eventCallbacks, unrelatedEvents, syntheticControl, false) != 0)
            throw new AssertionError("fake Telecom admission submission");
        var submitted = callActivity.ownTelecom;
        if (submitted.submissions != 1 || submitted.executor != callExecutor || submitted.receiver != callResult
                || submitted.handshakes != controlCallbacks || submitted.events != eventCallbacks
                || submitted.attributes.direction != 2 || submitted.attributes.type != 1
                || !"sip".equals(submitted.attributes.address.getScheme()))
            throw new AssertionError("exact app-owned admission arguments");
        callActivity.ownTelecom.throwAfterSubmission = true;
        try {
            voipSubmitAdmission(callActivity, callExecutor, callResult, controlCallbacks,
                    new android.telecom.CallEventCallback() {}, unrelatedEvents, syntheticControl, true);
            throw new AssertionError("submission exception disappeared");
        } catch (IllegalStateException expected) {
            if (!"synthetic admission dispatch".equals(expected.getMessage()) || submitted.submissions != 2)
                throw expected;
        }
        android.os.OutcomeReceiver<android.telecom.CallControl, android.telecom.CallException> admission =
                value -> { throw new AssertionError("admission fixture never dispatches"); };
        android.os.OutcomeReceiver<android.telecom.CallControl, android.telecom.CallException> alternative =
                value -> { throw new AssertionError("wrong admission receiver"); };
        var admittedControl = new android.telecom.CallControl();
        var timeout = new android.telecom.CallException(null, 6);
        if (voipAdmission(admittedControl, admission, alternative, timeout, true) != 0
                || voipAdmission(admittedControl, admission, alternative, timeout, false) != 0
                || admittedControl.activeRequests != 0 || admittedControl.routeRequests != 0)
            throw new AssertionError("own VoIP admission correlation");
        for (boolean route : new boolean[] {false, true}) {
            for (int code : new int[] {3, 5, 6, 99}) {
                var rejected = new android.telecom.CallControl();
                var cause = new android.telecom.CallException("not copied", code);
                rejected.activationFailure = cause;
                rejected.routeFailure = cause;
                var count = new java.util.concurrent.atomic.AtomicInteger();
                android.os.OutcomeReceiver<Void, android.telecom.CallException> outcome =
                        new android.os.OutcomeReceiver<>() {
                            public void onResult(Void value) { throw new AssertionError("unexpected success"); }
                            public void onError(android.telecom.CallException error) {
                                if (error != cause) throw new AssertionError("unexpected exception");
                                count.incrementAndGet();
                            }
                        };
                var available = java.util.List.of(new android.telecom.CallEndpoint(4));
                if (voipTypedFailure(rejected, Runnable::run, outcome, cause, available, code, route) != 0
                        || count.get() != 1)
                    throw new AssertionError("typed platform failure disposition");
            }
        }
        var answerSpy = new android.telecom.CallControl();
        var answerCount = new java.util.concurrent.atomic.AtomicInteger();
        if (voipAudioAnswer(answerSpy, Runnable::run, value -> answerCount.incrementAndGet(),
                    value -> { throw new AssertionError("wrong receiver called"); }) != 0
                || answerSpy.answerRequests != 1
                || answerSpy.lastAnswerType != android.telecom.CallAttributes.AUDIO_CALL
                || answerCount.get() != 1)
            throw new AssertionError("VoIP explicit audio answer dispatch");
        var disconnectSpy = new android.telecom.CallControl();
        var disconnectCount = new java.util.concurrent.atomic.AtomicInteger();
        if (voipDisconnect(disconnectSpy, Runnable::run, value -> disconnectCount.incrementAndGet(),
                    value -> { throw new AssertionError("wrong receiver called"); }) != 0
                || disconnectSpy.disconnectRequests != 1
                || disconnectSpy.lastDisconnectCode != android.telecom.DisconnectCause.LOCAL
                || disconnectCount.get() != 1)
            throw new AssertionError("VoIP local disconnect dispatch");
        var routeSpy = new android.telecom.CallControl();
        var streaming = new android.telecom.CallEndpoint(5);
        var routeCount = new java.util.concurrent.atomic.AtomicInteger();
        if (voipRouteRequest(routeSpy, Runnable::run, java.util.List.of(speaker, speakerAgain),
                    java.util.List.of(speakerAgain, speaker, streaming),
                    value -> routeCount.incrementAndGet(), value -> routeCount.incrementAndGet(),
                    value -> routeCount.incrementAndGet()) != 0
                || routeSpy.routeRequests != 2 || routeSpy.lastRoute != speakerAgain
                || routeCount.get() != 2)
            throw new AssertionError("VoIP route request did not preserve fresh exact choice");
        var report = new android.telecom.CallEndpoint(4,
                new android.os.ParcelUuid(speakerAgain.getIdentifier().value()));
        var wrongEndpointKind = new android.telecom.CallEndpoint(1, speakerAgain.getIdentifier());
        if (voipRouteCatalog(java.util.List.of(speaker, speakerAgain),
                java.util.List.of(speakerAgain, speaker), java.util.List.of(speaker, "wrong endpoint"),
                java.util.List.of(), speakerAgain, report, new android.telecom.CallEndpoint(4),
                java.util.List.of(speakerAgain, report), wrongEndpointKind) != 0)
            throw new AssertionError("VoIP route catalog generation/ownership");
        if (voipEndpointList(java.util.List.of(speaker, speakerAgain, future), 0) != 0
                || voipEndpointList(java.util.List.of(), 1) != 0
                || voipEndpointList(java.util.List.of("not an endpoint"), 2) != 0
                || voipEndpointList("not a list", 3) != 0
                || voipEndpointList(java.util.Collections.nCopies(65, speaker), 4) != 0)
            throw new AssertionError("bounded own-call endpoint list");
        var brokenEndpoints = new java.util.AbstractList<Object>() {
            @Override public int size() { return 1; }
            @Override public Object get(int index) { throw new IllegalStateException("endpoint fixture"); }
        };
        try {
            voipEndpointList(brokenEndpoints, 5);
            throw new AssertionError("endpoint list exception was lost");
        } catch (IllegalStateException expected) {
            if (!"endpoint fixture".equals(expected.getMessage())) throw expected;
        }
        if (voipAck(callbackResults::add, 0) != 0 || voipAck(callbackResults::add, 1) != 0
                || !callbackResults.equals(java.util.List.of(true, false)))
            throw new AssertionError("VoIP synthetic Consumer outcome mismatch");
        int[] attempts = {0};
        if (voipAck(value -> { attempts[0]++; throw new IllegalStateException("synthetic callback failure"); }, 2) != 0 || attempts[0] != 1)
            throw new AssertionError("VoIP callback failure was not uncertain/once only");
        if (handlerRequests() != 0 || android.os.Handler.dispatch() != 9876543210L || HandlerFixture.calls != 1)
            throw new AssertionError("main Handler identity and delay mismatch");
        if (frameRequests() != 0) throw new AssertionError("frame requests mismatch");
        android.view.Choreographer.getInstance().dispatch(9876543210123L);
        android.view.Choreographer.getInstance().dispatch(123L);
        if (FrameFixture.calls != 1 || FrameFixture.last != 9876543210123L)
            throw new AssertionError("frame identity/removal mismatch");
        ClassLoader own = JniSmoke.class.getClassLoader();
        ClassLoader platform = java.sql.Driver.class.getClassLoader();
        if (parentIdentity(own.getParent(), own, platform.getParent()) != 0)
            throw new AssertionError("ClassLoader parent identity mismatch");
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
        if (constructLoader(own, false) != 0) throw new AssertionError("loader construction failed");
        try {
            constructLoader(own, true);
            throw new AssertionError("expected constructor exception");
        } catch (IllegalStateException expected) {
            if (!expected.getMessage().equals("fixture rejection")) throw expected;
        }
        if (readInt(false) != 42) throw new AssertionError("incorrect Java static field");
        try {
            readInt(true);
            throw new AssertionError("wrong Java field type accepted");
        } catch (NoSuchFieldError expected) {
            // JNI lookup uses the exact int signature, not a conversion.
        }
        if (vmThreads() != 0) throw new AssertionError("incorrect VM thread state");
        if (vmGlobalClass(false) != 0) throw new AssertionError("global class lifetime mismatch");
        try {
            vmGlobalClass(true);
            throw new AssertionError("global cleanup lost pending exception");
        } catch (NoClassDefFoundError expected) {
            // Global cleanup on this Java-owned thread must preserve the exception.
        }
        if (allocStateless() == null || constructions != 0)
            throw new AssertionError("instance must not invoke its constructor");
        if (bind(own) != 0) throw new AssertionError("reference or registration failed");
        java.nio.ByteBuffer nonempty = buffer(false);
        if (nonempty.position() != 0 || nonempty.limit() != 4
                || nonempty.getInt() != 0x00017fff)
            throw new AssertionError("buffer bytes or bounds differ");
        if (buffer(true).remaining() != 0) throw new AssertionError("empty buffer failed");
        if (callback(41) != 42) throw new AssertionError("callback not registered");
        try {
            missingClass();
            throw new AssertionError("missing Java exception");
        } catch (NoClassDefFoundError expected) {
            if (callback(9) != 10) throw new AssertionError("callback stopped working");
        }
        for (int mode = 0; mode < 3; mode++) {
            android.content.Context privateContext = new android.content.Context();
            privateContext.privateBindMode = mode;
            var connection = new android.content.ServiceConnection() {};
            if (privateServiceContract(privateContext, connection, mode) != 0
                    || privateContext.privateBindRequests != 1 || privateContext.privateUnbindRequests != 1) {
                throw new AssertionError("private Service submission/cleanup mismatch: " + mode);
            }
        }
        if (normalizePlatformRefs() != 0) throw new AssertionError("JNI returned reference ownership mismatch");
        long[] longs = {11L, 0x200000001L, -0x300000002L, 33L};
        byte[] notLong = {4, 6};
        if (longArrayRegion(longs, notLong) != 0
                || !java.util.Arrays.equals(longs, new long[] {11L, Long.MIN_VALUE + 7, 0x100000003L, 33L})
                || !java.util.Arrays.equals(notLong, new byte[] {4, 6})) {
            throw new AssertionError("JNI long region copy changed the wrong elements");
        }
        int[] ints = {11, 0x60000001, -0x50000002, 33};
        long[] notInt = {4L, 6L};
        if (intArrayRegion(ints, notInt) != 0
                || !java.util.Arrays.equals(ints, new int[] {11, Integer.MIN_VALUE + 9, 0x70000007, 33})
                || !java.util.Arrays.equals(notInt, new long[] {4L, 6L})) {
            throw new AssertionError("JNI int region copy changed the wrong elements");
        }
        short[] shorts = {11, 0x6001, -0x5002, 33};
        int[] notShort = {4, 6};
        if (shortArrayRegion(shorts, notShort) != 0
                || !java.util.Arrays.equals(shorts, new short[] {11, Short.MIN_VALUE + 9, 0x7007, 33})
                || !java.util.Arrays.equals(notShort, new int[] {4, 6})) {
            throw new AssertionError("JNI short region copy changed the wrong elements");
        }
        float[] floatBits = {11, -0.0f, Float.intBitsToFloat(0x7fc01234), 33};
        int[] notFloat = {4, 6};
        if (floatBitsRegion(floatBits, notFloat) != 0 || floatBits[0] != 11 || floatBits[3] != 33
                || Float.floatToRawIntBits(floatBits[1]) != 1
                || Float.floatToRawIntBits(floatBits[2]) != 0x7fc05678
                || !java.util.Arrays.equals(notFloat, new int[] {4, 6})) {
            throw new AssertionError("JNI exact float region changed bits or surrounding values");
        }
        double[] doubleBits = {11, -0.0, Double.longBitsToDouble(0x7ff8000000001234L), 33};
        int[] notDouble = {4, 6};
        if (doubleBitsRegion(doubleBits, notDouble) != 0 || doubleBits[0] != 11 || doubleBits[3] != 33
                || Double.doubleToRawLongBits(doubleBits[1]) != 1
                || Double.doubleToRawLongBits(doubleBits[2]) != 0x7ff8000000005678L
                || !java.util.Arrays.equals(notDouble, new int[] {4, 6})) {
            throw new AssertionError("JNI exact double region changed bits or surrounding values");
        }
        char[] chars = {11, 0xd83d, 0xde80, 33};
        short[] notChar = {4, 6};
        if (charArrayRegion(chars, notChar) != 0
                || !java.util.Arrays.equals(chars, new char[] {11, 0xd800, 0, 33})
                || !java.util.Arrays.equals(notChar, new short[] {4, 6})) {
            throw new AssertionError("JNI char region did not preserve raw UTF-16 units and adjacent values");
        }
        boolean[] flags = {true, false, true, false};
        int[] notBoolean = {4, 6};
        if (booleanArrayRegion(flags, notBoolean) != 0
                || !java.util.Arrays.equals(flags, new boolean[] {true, true, false, false})
                || !java.util.Arrays.equals(notBoolean, new int[] {4, 6})) {
            throw new AssertionError("JNI boolean region touched an invalid value or neighboring item");
        }
        int[] localInts = {31, -8, 17, 62};
        byte[] notLocalInts = {4, 6};
        if (localIntArray(localInts, notLocalInts) != 0
                || !java.util.Arrays.equals(localInts, new int[] {31, Integer.MIN_VALUE + 5, 0x70000009, 62})
                || !java.util.Arrays.equals(notLocalInts, new byte[] {4, 6})) {
            throw new AssertionError("local int array regions changed an unexpected value");
        }
        System.out.println("Direct JNI smoke passed");
    }
}
