package dev.lutinrs.runnable;

import android.app.Activity;
import android.app.Instrumentation;
import android.os.Bundle;
import android.os.SharedMemory;
import android.system.ErrnoException;
import android.system.OsConstants;
import java.nio.ByteBuffer;
import android.content.Context;
import android.hardware.HardwareBuffer;
import android.hardware.SyncFence;
import android.graphics.ImageFormat;
import android.media.Image;
import android.media.ImageWriter;
import android.media.AudioManager;
import android.media.AudioDeviceInfo;
import android.media.AudioFormat;
import android.media.AudioProfile;
import android.opengl.EGL14;
import android.opengl.EGL15;
import android.opengl.EGLConfig;
import android.opengl.EGLContext;
import android.opengl.EGLDisplay;
import android.opengl.EGLExt;
import android.opengl.EGLSurface;
import android.opengl.EGLSync;
import android.opengl.GLES20;
import java.io.IOException;
import android.graphics.SurfaceTexture;
import android.hardware.camera2.CameraAccessException;
import android.hardware.camera2.CameraManager;
import android.net.ConnectivityManager;
import android.os.ParcelUuid;
import android.telecom.CallEndpoint;
import android.telecom.CallAttributes;
import android.telecom.CallControl;
import android.telecom.CallControlCallback;
import android.telecom.CallEventCallback;
import android.telecom.TelecomManager;
import android.telecom.CallException;
import android.telecom.DisconnectCause;
import android.telecom.ConnectionService;
import android.view.MotionEvent;
import android.view.Surface;
import java.lang.reflect.Modifier;
import android.os.OutcomeReceiver;
import java.util.concurrent.Executor;
import java.util.function.Consumer;
import java.util.Arrays;
import java.util.List;

/** Disposable API 34+ fixture: no Telecom service, permissions or call. */
public final class VoipEndpointsInstrumentation extends Instrumentation implements Consumer<Boolean> {
    private int disconnectAcks;

    // Use this fixture instance so the Android-stub javac and one-class
    // packaging path need neither LambdaMetafactory nor an inner class.
    @Override public void accept(Boolean value) {
        disconnectAcks += Boolean.TRUE.equals(value) ? 1 : 100;
    }

    private static native int verifyThermalCallbackFixture(int session);
    private int thermalCallbackFixture;
    private boolean fileAllocationFixture;
    private static native int verifyAppFileAllocation(int fd, long size, long blocks, long ioSize);

    private static native int verifyChoices(List<?> available, List<?> replacement, CallEndpoint first,
            CallEndpoint second, CallEndpoint third, CallEndpoint reported, CallEndpoint unmatched,
            List<?> duplicateIds);

    private static native int verifyDisconnectRequest(DisconnectCause cause, Consumer<Boolean> result,
            Object wrong);

    private static native int verifyFailureCodes(CallException notTracked, CallException timedOut);

    private static native int verifyNetworkRefusal(Context context,
            ConnectivityManager.NetworkCallback callback);

    private static native ConnectivityManager.NetworkCallback newNetworkFixture(ClassLoader loader);
    private static native int networkFixtureCount();
    private static native int verifyStaticCameraMetadata(int fixtureId, int exposure, int whiteBalance, int focus);
    private static native int verifyExposureCompensation(int id, int min, int max, int numerator, int denominator);
    private static native int verifyMandatoryCameraStreams(Context context, int fixtureId, int rowCount);
    private static native int verifyNativeCameraPair(Context context, int fixtureId, boolean advertised);
    private static native int verifyLogicalCamera(int fixtureId, int sdkMembers);
    private static native int verifyAutoLocks(int id, int ae, int awb);
    private static native int verifyStabilization(int id, int videoCount, long videoBits,
                                                  int opticalCount, long opticalBits);
    private static native int verifyFocusLimits(int id, float minimum, float hyperfocal, int calibration);
    private static native int verifyRawStaticLevels(int id, int filter, int white, int a, int b, int c, int d);
    private static native int verifyLensPoseTransform();
    private static native int verifyLensPose(int id, int reference, int rotationLength,
            float x, float y, float z, float w, int centerLength, float cx, float cy, float cz);
    private static native int verifyStaticBayerRange();
    private static native int verifySensorTestPattern(int id, int count, int index, int value);
    private static native int verifySolidColorMetadataWords(int r, int ge, int go, int b);
    private static native AudioManager.OnCommunicationDeviceChangedListener newCommunicationRouteFixture(ClassLoader loader);
    private static native int communicationRouteFixtureCount();
    private static native AudioManager.OnAudioFocusChangeListener newAudioFocusFixture(ClassLoader loader);
    private static native int audioFocusFixtureCount();
    private static native int verifyIncomingDial(android.content.Intent intent, int scenario);
    private static native int verifyOutputProfiles(android.content.Context context, int sinks, int profiles,
            int pcm16, int pcmFloat, int noEncapsulation, int stereo, int back51, int side51);
    private static native int verifyMissingDocumentGrant(Context context, android.content.Intent intent);
    private static native int verifySharedMemory(Object memory, Object wrong);

    private static int checkSharedMemoryHandoff() throws ErrnoException {
        try (SharedMemory source = SharedMemory.create("lutinrs-java-smoke", 32)) {
            ByteBuffer writable = source.mapReadWrite();
            try {
                writable.put(new byte[]{17, 34, 51, 68});
            } finally {
                SharedMemory.unmap(writable);
            }
            if (!source.setProtect(OsConstants.PROT_READ)) return 31;
            int verified = verifySharedMemory(source, new Object());
            if (verified != 0) return verified;
            ByteBuffer stillOpen = source.mapReadOnly();
            try {
                if (stillOpen.get(0) != 17 || stillOpen.get(3) != 68) return 32;
            } finally {
                SharedMemory.unmap(stillOpen);
            }
            return 0;
        }
    }

    private static native int holdOwnHardwareBuffer(Object buffer, Object wrong);
    private static native int verifyHardwareWriteRegion();
    private static native int inspectRetainedHardwareBuffer();
    private static native HardwareBuffer exportOwnHardwareBuffer();
    private static native int inspectExportedHardwareIdentity(Object buffer);

    private static int checkHardwareBufferHandoff() {
        try (HardwareBuffer original = HardwareBuffer.create(7, 3, HardwareBuffer.RGBA_8888, 1,
                HardwareBuffer.USAGE_CPU_READ_RARELY | HardwareBuffer.USAGE_CPU_WRITE_RARELY)) {
            int hold = holdOwnHardwareBuffer(original, new Object());
            if (hold != 0) return hold;
        }
        int retained = inspectRetainedHardwareBuffer();
        if (retained != 0) return retained;
        try (HardwareBuffer exported = exportOwnHardwareBuffer()) {
            if (exported == null || exported.getWidth() != 9 || exported.getHeight() != 5
                    || exported.getLayers() != 1 || exported.getFormat() != HardwareBuffer.RGBA_8888) {
                return 9;
            }
            return inspectExportedHardwareIdentity(exported);
        }
    }

    private static native int verifyOwnKeyEvent(Object event, Object wrong);
    private static native int verifyOwnKeyCharacter(Object mapped, Object unmapped, Object wrong);
    private static native int verifyOwnDeadKey();
    private static native int verifyAppByteRegion(Object bytes, Object ints);
    private static native int verifyAppByteWrite(Object bytes, Object ints);
    private static native int verifyAppSoftwareBitmap(Object bitmap, Object alternative, Object wrong);

    private static native int retainHardwareBitmapMetadata(Object bitmap, Object original, Object software);
    private static native int inspectRetainedBitmapMetadata();

    private static native int exerciseBitmapUnwind(Object bitmap);

    private static native int editOwnBitmapRows(Object writable, Object immutable);

    private static int checkBitmapRowsEdit() {
        android.graphics.Bitmap target = android.graphics.Bitmap.createBitmap(
                2, 1, android.graphics.Bitmap.Config.ARGB_8888);
        android.graphics.Bitmap immutable = null;
        try {
            target.setPixel(0, 0, 0xffff0000);
            target.setPixel(1, 0, 0xff00ff00);
            immutable = target.copy(android.graphics.Bitmap.Config.ARGB_8888, false);
            if (immutable == null) return 10;
            int status = editOwnBitmapRows(target, immutable);
            if (status != 0) return status;
            return target.getPixel(0, 0) == 0xffff0000 && target.getPixel(1, 0) == 0xff345678
                    && immutable.getPixel(1, 0) == 0xff00ff00 ? 0 : 11;
        } finally {
            if (immutable != null) immutable.recycle();
            target.recycle();
        }
    }

    private static int checkBitmapUnwind() {
        android.graphics.Bitmap bitmap = android.graphics.Bitmap.createBitmap(
                1, 1, android.graphics.Bitmap.Config.ARGB_8888);
        try {
            bitmap.setPixel(0, 0, 0xff123456);
            final int before = bitmap.getGenerationId();
            int status = exerciseBitmapUnwind(bitmap);
            if (status != 0) return status;
            // API 35's NDK unlock notifies Skia even for this read-only path.
            if (bitmap.getGenerationId() == before) return 4;
            return bitmap.getPixel(0, 0) == 0xff123456 ? 0 : 5;
        } finally {
            bitmap.recycle();
        }
    }

    private static int checkAppHardwareBitmap() {
        android.graphics.Bitmap software = android.graphics.Bitmap.createBitmap(
                1, 1, android.graphics.Bitmap.Config.ARGB_8888);
        try (android.hardware.HardwareBuffer buffer = android.hardware.HardwareBuffer.create(
                3, 2, android.hardware.HardwareBuffer.RGBA_8888, 1,
                android.hardware.HardwareBuffer.USAGE_GPU_SAMPLED_IMAGE)) {
            android.graphics.Bitmap wrapped = android.graphics.Bitmap.wrapHardwareBuffer(
                    buffer, android.graphics.ColorSpace.get(android.graphics.ColorSpace.Named.SRGB));
            if (wrapped == null) return 10;
            try {
                int status = retainHardwareBitmapMetadata(wrapped, buffer, software);
                if (status != 0) return 20 + status;
            } finally {
                wrapped.recycle();
            }
        } finally {
            software.recycle();
        }
        return inspectRetainedBitmapMetadata();
    }

    private static int checkAppSoftwareBitmap() {
        android.graphics.Bitmap image = android.graphics.Bitmap.createBitmap(
                new int[]{0xffff0000, 0xff00ff00, 0xff0000ff, 0xffffffff}, 2, 2,
                android.graphics.Bitmap.Config.ARGB_8888);
        android.graphics.Bitmap alternative = android.graphics.Bitmap.createBitmap(
                1, 1, android.graphics.Bitmap.Config.RGB_565);
        try {
            int status = verifyAppSoftwareBitmap(image, alternative, new int[]{0});
            return status == 0 && image.getPixel(1, 1) != 0xffffffff ? 5 : status;
        } finally {
            alternative.recycle();
            image.recycle();
        }
    }
    private static native int verifyAppDirectBytes(Object direct, Object slice, Object heap,
                                                   Object empty, Object wrong);

    private static int checkAppDirectBytes() {
        java.nio.ByteBuffer direct = java.nio.ByteBuffer.allocateDirect(8);
        for (int i = 0; i < 8; i++) direct.put(i, (byte)(0x10 + i));
        direct.position(2);
        direct.limit(6);
        java.nio.ByteBuffer slice = direct.slice().asReadOnlyBuffer();
        slice.position(1);
        int outcome = verifyAppDirectBytes(direct, slice, java.nio.ByteBuffer.allocate(8),
                java.nio.ByteBuffer.allocateDirect(0), new Object());
        if (outcome != 0) return outcome;
        if (direct.position() != 2 || direct.limit() != 6
                || slice.position() != 1 || slice.limit() != 4) return 8;
        java.nio.ByteBuffer whole = direct.duplicate();
        whole.clear();
        int[] expected = {0x10, 0x11, 0xa1, 0xa2, 0xa3, 0xa4, 0x16, 0x17};
        for (int i = 0; i < expected.length; i++) {
            if (Byte.toUnsignedInt(whole.get(i)) != expected[i]) return 9;
        }
        return 0;
    }

    private static int checkOwnKeyCharacter() {
        android.view.KeyEvent mapped = new android.view.KeyEvent(1100L, 1125L,
                android.view.KeyEvent.ACTION_DOWN, android.view.KeyEvent.KEYCODE_A, 0,
                android.view.KeyEvent.META_SHIFT_ON, android.view.KeyCharacterMap.VIRTUAL_KEYBOARD,
                0, 0, android.view.InputDevice.SOURCE_KEYBOARD);
        android.view.KeyEvent unmapped = new android.view.KeyEvent(1100L, 1125L,
                android.view.KeyEvent.ACTION_DOWN, android.view.KeyEvent.KEYCODE_SHIFT_LEFT, 0,
                0, android.view.KeyCharacterMap.VIRTUAL_KEYBOARD,
                0, 0, android.view.InputDevice.SOURCE_KEYBOARD);
        if (mapped.getUnicodeChar() != 'A' || mapped.getUnicodeChar(0) != 'a'
                || unmapped.getUnicodeChar() != 0) return 5;
        return verifyOwnKeyCharacter(mapped, unmapped, new Object());
    }

    private static int checkOwnKeyEventCopy() {
        android.view.KeyEvent event = new android.view.KeyEvent(1100L, 1125L,
                android.view.KeyEvent.ACTION_DOWN, android.view.KeyEvent.KEYCODE_DPAD_CENTER,
                2, android.view.KeyEvent.META_SHIFT_ON | android.view.KeyEvent.META_CTRL_ON,
                7, 42, android.view.KeyEvent.FLAG_LONG_PRESS, android.view.InputDevice.SOURCE_KEYBOARD);
        return verifyOwnKeyEvent(event, new Object());
    }

    private static native MotionEvent makeJavaMotionPeer(MotionEvent event);
    private static native int verifyMotionClassification(MotionEvent event, int sdkValue);
    private static native int verifyNativeButtonEdge(MotionEvent event, boolean isButton);

    private static int checkNativeButtonEdge() {
        MotionEvent move = MotionEvent.obtain(1000L, 1010L, MotionEvent.ACTION_MOVE, 3.5f, 4.25f, 0);
        MotionEvent edge = MotionEvent.obtain(1000L, 1010L, MotionEvent.ACTION_BUTTON_PRESS, 3.5f, 4.25f, 0);
        try {
            if (edge.getActionButton() != 0) return 826; // Public obtain does not set the action button.
            int ordinary = verifyNativeButtonEdge(move, false);
            return ordinary == 0 ? verifyNativeButtonEdge(edge, true) : ordinary;
        } finally {
            move.recycle();
            edge.recycle();
        }
    }

    private static int checkMotionClassification() {
        MotionEvent sample = MotionEvent.obtain(1000L, 1010L, MotionEvent.ACTION_MOVE, 3.5f, 4.25f, 0);
        try {
            return verifyMotionClassification(sample, sample.getClassification());
        } finally {
            sample.recycle();
        }
    }

    private static int checkJavaMotionPeer() {
        MotionEvent sample = MotionEvent.obtain(1000L, 1010L, MotionEvent.ACTION_MOVE, 3.5f, 4.25f, 0);
        MotionEvent peer;
        try {
            sample.setSource(android.view.InputDevice.SOURCE_TOUCHSCREEN);
            sample.addBatch(1020L, 5.25f, 6.5f, 0.75f, 1.0f, 0);
            peer = makeJavaMotionPeer(sample);
            if (peer == sample) return 1;
            if (peer == null) return 2;
            sample.offsetLocation(16.0f, 32.0f);
        } finally {
            sample.recycle();
        }
        try {
            if (peer.getSource() != android.view.InputDevice.SOURCE_TOUCHSCREEN
                    || peer.getActionMasked() != MotionEvent.ACTION_MOVE
                    || peer.getDownTime() != 1000L || peer.getEventTime() != 1020L
                    || peer.getPointerCount() != 1 || peer.getHistorySize() != 1
                    || peer.getHistoricalEventTime(0) != 1010L
                    || peer.getHistoricalX(0) != 3.5f || peer.getHistoricalY(0) != 4.25f
                    || peer.getX() != 5.25f || peer.getY() != 6.5f
                    || peer.getPressure() != 0.75f) return 3;
            return 0;
        } finally {
            peer.recycle();
        }
    }

    private static native int copyOwnMotionEvent(Object event, Object wrong);
    private static native int inspectCopiedMotionEvent();

    private static int checkMotionEventCopy() {
        MotionEvent sample = MotionEvent.obtain(1000L, 1010L, MotionEvent.ACTION_MOVE, 3.5f, 4.25f, 0);
        try {
            sample.addBatch(1020L, 5.25f, 6.5f, 0.75f, 1.0f, 0);
            int copied = copyOwnMotionEvent(sample, new Object());
            if (copied != 0) return copied;
        } finally {
            sample.recycle();
        }
        return inspectCopiedMotionEvent();
    }

    private static native int inspectMultiMotionEvent(boolean reversed);
    private static native int inspectContactChange(int kind, int pointerId, int index);

    private static int checkMotionContactChanges() {
        final int second = 1 << MotionEvent.ACTION_POINTER_INDEX_SHIFT;
        // action, pointer count, flags, expected transition, changed ID, index
        int[][] cases = {
            {MotionEvent.ACTION_DOWN, 1, 0, 1, 2, 0},
            {MotionEvent.ACTION_POINTER_DOWN | second, 2, 0, 1, 8, 1},
            {MotionEvent.ACTION_POINTER_UP | second, 2, 0, 2, 8, 1},
            {MotionEvent.ACTION_POINTER_UP | second, 2, MotionEvent.FLAG_CANCELED, 3, 8, 1},
            {MotionEvent.ACTION_UP, 1, 0, 2, 2, 0},
            {MotionEvent.ACTION_CANCEL, 2, MotionEvent.FLAG_CANCELED, 4, -1, -1},
            {MotionEvent.ACTION_MOVE, 2, 0, 0, -1, -1}
        };
        int fixture = 0;
        for (int[] test : cases) {
            fixture++;
            MotionEvent.PointerProperties[] properties = new MotionEvent.PointerProperties[test[1]];
            MotionEvent.PointerCoords[] coords = new MotionEvent.PointerCoords[test[1]];
            for (int i = 0; i < test[1]; i++) {
                properties[i] = new MotionEvent.PointerProperties();
                properties[i].id = i == 0 ? 2 : 8;
                properties[i].toolType = MotionEvent.TOOL_TYPE_FINGER;
                coords[i] = pointerCoords(1.0f + i, 2.0f, 0.5f);
            }
            MotionEvent event = MotionEvent.obtain(2000L, 2010L, test[0], test[1],
                    properties, coords, 0, 0, 1.0f, 1.0f, 0, 0,
                    android.view.InputDevice.SOURCE_TOUCHSCREEN, test[2]);
            try {
                int copied = copyOwnMotionEvent(event, new Object());
                if (copied != 0) return fixture * 100 + copied;
            } finally {
                event.recycle();
            }
            int status = inspectContactChange(test[3], test[4], test[5]);
            if (status != 0) return fixture * 100 + 50 + status;
        }
        return 0;
    }


    private static MotionEvent.PointerCoords pointerCoords(float x, float y, float pressure) {
        MotionEvent.PointerCoords value = new MotionEvent.PointerCoords();
        value.x = x;
        value.y = y;
        value.pressure = pressure;
        value.size = 1.0f;
        return value;
    }

    private static int checkMultiMotionEventCopy() {
        int forward = checkMultiMotionEventCopy(false);
        if (forward != 0) return forward;
        int reversed = checkMultiMotionEventCopy(true);
        return reversed == 0 ? 0 : 100 + reversed;
    }

    private static int checkMultiMotionEventCopy(boolean reversed) {
        final int firstIndex = reversed ? 1 : 0;
        final int secondIndex = reversed ? 0 : 1;
        MotionEvent.PointerProperties first = new MotionEvent.PointerProperties();
        first.id = 2;
        first.toolType = MotionEvent.TOOL_TYPE_FINGER;
        MotionEvent.PointerProperties second = new MotionEvent.PointerProperties();
        second.id = 8;
        second.toolType = MotionEvent.TOOL_TYPE_FINGER;
        MotionEvent.PointerProperties[] properties = new MotionEvent.PointerProperties[2];
        properties[firstIndex] = first;
        properties[secondIndex] = second;
        MotionEvent.PointerCoords[] history = new MotionEvent.PointerCoords[2];
        history[firstIndex] = pointerCoords(1.5f, 2.25f, 0.25f);
        history[secondIndex] = pointerCoords(11.5f, 12.25f, 0.5f);
        MotionEvent sample = MotionEvent.obtain(2000L, 2010L, MotionEvent.ACTION_MOVE, 2,
                properties, history, android.view.KeyEvent.META_SHIFT_ON, 0, 0.5f, 2.0f, 23,
                MotionEvent.EDGE_TOP | MotionEvent.EDGE_LEFT, android.view.InputDevice.SOURCE_TOUCHSCREEN,
                MotionEvent.FLAG_WINDOW_IS_PARTIALLY_OBSCURED);
        try {
            MotionEvent.PointerCoords[] current = new MotionEvent.PointerCoords[2];
            current[firstIndex] = pointerCoords(3.5f, 4.25f, 0.75f);
            current[secondIndex] = pointerCoords(13.5f, 14.25f, 0.625f);
            sample.addBatch(2020L, current, android.view.KeyEvent.META_SHIFT_ON);
            // Only the local transform changes. Do not inject the fixture.
            sample.offsetLocation(32.0f, -4.0f);
            if (sample.getRawX(firstIndex) != 3.5f || sample.getRawY(firstIndex) != 4.25f
                    || sample.getRawX(secondIndex) != 13.5f || sample.getRawY(secondIndex) != 14.25f
                    || sample.getX(secondIndex) != 45.5f || sample.getY(secondIndex) != 10.25f
                    || sample.getHistorySize() != 1
                    || sample.getHistoricalX(firstIndex, 0) != 33.5f || sample.getHistoricalY(firstIndex, 0) != -1.75f
                    || sample.getHistoricalX(secondIndex, 0) != 43.5f || sample.getHistoricalY(secondIndex, 0) != 8.25f) return 18;
            if (sample.getActionMasked() != MotionEvent.ACTION_MOVE
                    || sample.getSource() != android.view.InputDevice.SOURCE_TOUCHSCREEN
                    || sample.getDeviceId() != 23 || sample.getButtonState() != 0
                    || sample.getFlags() != MotionEvent.FLAG_WINDOW_IS_PARTIALLY_OBSCURED
                    || sample.getEdgeFlags() != (MotionEvent.EDGE_TOP | MotionEvent.EDGE_LEFT)
                    || sample.getMetaState() != android.view.KeyEvent.META_SHIFT_ON
                    || sample.getDownTime() != 2000L || sample.getEventTime() != 2020L
                    || sample.getXPrecision() != 0.5f || sample.getYPrecision() != 2.0f) return 22;
            int copied = copyOwnMotionEvent(sample, new Object());
            if (copied != 0) return copied;
        } finally {
            sample.recycle();
        }
        return inspectMultiMotionEvent(reversed);
    }

    private static native Surface exportOwnSurface();
    private static native int checkOwnSurfaceImport(Object surface, Object wrong);
    private static native int closeOwnSurfaceFixture();

    private static int verifySurfaceHandoff() {
        Surface surface = exportOwnSurface();
        if (surface == null) return 1;
        int status;
        int closed;
        try {
            status = surface.isValid() ? checkOwnSurfaceImport(surface, new Object()) : 2;
        } finally {
            try {
                surface.release();
            } finally {
                closed = closeOwnSurfaceFixture();
            }
        }
        return status != 0 ? status : closed;
    }

    private static native int verifyFencedOwnYuvImage();
    private static native Surface exportOwnP010Surface();
    private static native int verifyOwnP010Image();
    private static native void closeOwnP010Fixture();

    static int checkOwnP010Producer() {
        if (!HardwareBuffer.isSupported(32, 32, HardwareBuffer.YCBCR_P010, 1,
                HardwareBuffer.USAGE_CPU_READ_OFTEN | HardwareBuffer.USAGE_CPU_WRITE_OFTEN)) {
            return 100; // Explicitly unavailable before any queue allocation.
        }
        Surface surface = exportOwnP010Surface();
        if (surface == null) return 11;
        try (ImageWriter writer = new ImageWriter.Builder(surface)
                .setImageFormat(ImageFormat.YCBCR_P010)
                .setMaxImages(2).setUsage(HardwareBuffer.USAGE_CPU_WRITE_OFTEN).build()) {
            Image frame = writer.dequeueInputImage();
            boolean queued = false;
            try {
                Image.Plane[] planes = frame.getPlanes();
                if (planes.length != 3) return 12;
                for (int i = 0; i < 3; i++) {
                    ByteBuffer bytes = planes[i].getBuffer();
                    int side = i == 0 ? 32 : 16;
                    for (int y = 0; y < side; y++) {
                        for (int x = 0; x < side; x++) {
                            int code = i == 0 ? 64 + 3 * x + 5 * y
                                    : i == 1 ? 512 + 3 * x + y : 512 + x - 2 * y;
                            int off = y * planes[i].getRowStride() + x * planes[i].getPixelStride();
                            int word = code << 6;
                            bytes.put(off, (byte) word);
                            bytes.put(off + 1, (byte) (word >> 8));
                        }
                    }
                }
                frame.setTimestamp(1235000000L);
                writer.queueInputImage(frame);
                queued = true;
                return verifyOwnP010Image();
            } finally {
                if (!queued) frame.close();
            }
        } finally {
            surface.release();
            closeOwnP010Fixture();
        }
    }


    // Test-only SDK producer. Java's public EGL<->SyncFence handoff is used
    // deliberately: SyncFence fd import/export helpers are hidden Android APIs.
    private static int checkOwnYuvProducerFence() throws IOException {
        final int eglSyncNativeFenceAndroid = 0x3144;
        Surface surface = exportOwnSurface();
        if (surface == null) return 21;
        EGLDisplay display = EGL14.eglGetDisplay(EGL14.EGL_DEFAULT_DISPLAY);
        EGLContext context = EGL14.EGL_NO_CONTEXT;
        EGLSurface pbuffer = EGL14.EGL_NO_SURFACE;
        EGLSync sync = EGL15.EGL_NO_SYNC;
        boolean initialized = false;
        try {
            int[] version = new int[2];
            if (display == EGL14.EGL_NO_DISPLAY
                    || !EGL14.eglInitialize(display, version, 0, version, 1)) return 22;
            initialized = true;
            int[] configAttributes = {
                    EGL14.EGL_SURFACE_TYPE, EGL14.EGL_PBUFFER_BIT,
                    EGL14.EGL_RENDERABLE_TYPE, EGL14.EGL_OPENGL_ES2_BIT,
                    EGL14.EGL_RED_SIZE, 8, EGL14.EGL_NONE,
            };
            EGLConfig[] configs = new EGLConfig[1];
            int[] count = new int[1];
            if (!EGL14.eglChooseConfig(display, configAttributes, 0, configs, 0, 1, count, 0)
                    || count[0] == 0) return 23;
            context = EGL14.eglCreateContext(display, configs[0], EGL14.EGL_NO_CONTEXT,
                    new int[] { EGL14.EGL_CONTEXT_CLIENT_VERSION, 2, EGL14.EGL_NONE }, 0);
            pbuffer = EGL14.eglCreatePbufferSurface(display, configs[0],
                    new int[] { EGL14.EGL_WIDTH, 4, EGL14.EGL_HEIGHT, 4, EGL14.EGL_NONE }, 0);
            if (context == EGL14.EGL_NO_CONTEXT || pbuffer == EGL14.EGL_NO_SURFACE
                    || !EGL14.eglMakeCurrent(display, pbuffer, pbuffer, context)) return 24;
            // Private offscreen work; nothing obtained from the display.
            GLES20.glClearColor(0, 1, 0, 1);
            GLES20.glClear(GLES20.GL_COLOR_BUFFER_BIT);
            sync = EGL15.eglCreateSync(display, eglSyncNativeFenceAndroid,
                    new long[] { EGL14.EGL_NONE }, 0);
            if (sync == EGL15.EGL_NO_SYNC) return 25;
            GLES20.glFlush();
            try (SyncFence fence = EGLExt.eglDupNativeFenceFDANDROID(display, sync);
                 ImageWriter writer = ImageWriter.newInstance(surface, 2, ImageFormat.YUV_420_888)) {
                if (!fence.isValid()) return 26;
                Image frame = writer.dequeueInputImage();
                boolean queued = false;
                try {
                    Image.Plane[] planes = frame.getPlanes();
                    byte[] synthetic = {41, 119, (byte) 173};
                    if (planes.length != synthetic.length) return 27;
                    for (int i = 0; i < planes.length; i++) {
                        ByteBuffer bytes = planes[i].getBuffer();
                        // Chroma planes can overlap in a semiplanar image.
                        // Write only actual samples, not all bytes of the view.
                        int width = i == 0 ? 12 : 6;
                        int height = i == 0 ? 8 : 4;
                        for (int row = 0; row < height; row++) {
                            for (int col = 0; col < width; col++) {
                                int offset = row * planes[i].getRowStride()
                                        + col * planes[i].getPixelStride();
                                bytes.put(offset, synthetic[i]);
                            }
                        }
                    }
                    frame.setFence(fence);
                    writer.queueInputImage(frame);
                    queued = true;
                    return verifyFencedOwnYuvImage();
                } finally {
                    if (!queued) frame.close();
                }
            }
        } finally {
            if (initialized) {
                if (sync != EGL15.EGL_NO_SYNC) EGL15.eglDestroySync(display, sync);
                EGL14.eglMakeCurrent(display, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_SURFACE,
                        EGL14.EGL_NO_CONTEXT);
                if (pbuffer != EGL14.EGL_NO_SURFACE) EGL14.eglDestroySurface(display, pbuffer);
                if (context != EGL14.EGL_NO_CONTEXT) EGL14.eglDestroyContext(display, context);
                EGL14.eglTerminate(display);
            }
            try {
                surface.release();
            } finally {
                closeOwnSurfaceFixture();
            }
        }
    }

    private static native long ownDisplayModeReceipt(Activity active);
    private static native int checkRustKeepScreenOn(Activity active, int mode);

    private static boolean verifyKeepScreenOn(Activity active) {
        final int mask = android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON;
        final int initial = active.getWindow().getAttributes().flags;
        final boolean enabled = (initial & mask) != 0;
        final int old = enabled ? 1 : 0;
        final int other = enabled ? 0 : 1;
        try {
            if (checkRustKeepScreenOn(active, 0) != old
                || checkRustKeepScreenOn(active, enabled ? 2 : 1) != other
                || active.getWindow().getAttributes().flags != (initial ^ mask)) return false;
            return checkRustKeepScreenOn(active, enabled ? 1 : 2) == old
                && checkRustKeepScreenOn(active, 0) == old
                && active.getWindow().getAttributes().flags == initial;
        } finally {
            active.getWindow().setFlags(initial, mask);
        }
    }

    private static native boolean compareWindowBounds(
            Activity active, boolean maximum, int left, int top, int right, int bottom);

    private static native boolean checkStableWindowLayoutNative(Activity active,
            int left, int top, int right, int bottom,
            int insetLeft, int insetTop, int insetRight, int insetBottom);

    private static boolean compareStableWindowLayout(Activity active) {
        android.view.WindowMetrics current = active.getWindowManager().getCurrentWindowMetrics();
        android.graphics.Rect bounds = current.getBounds();
        android.graphics.Insets insets = current.getWindowInsets().getInsetsIgnoringVisibility(
                android.view.WindowInsets.Type.systemBars() | android.view.WindowInsets.Type.displayCutout());
        return checkStableWindowLayoutNative(active, bounds.left, bounds.top, bounds.right, bounds.bottom,
                insets.left, insets.top, insets.right, insets.bottom);
    }

    private static boolean compareWindowMetrics(Activity active) {
        android.view.WindowManager manager = active.getWindowManager();
        android.graphics.Rect current = manager.getCurrentWindowMetrics().getBounds();
        android.graphics.Rect maximum = manager.getMaximumWindowMetrics().getBounds();
        return !current.isEmpty() && !maximum.isEmpty()
                && compareWindowBounds(active, false, current.left, current.top, current.right, current.bottom)
                && compareWindowBounds(active, true, maximum.left, maximum.top, maximum.right, maximum.bottom);
    }
    private static native int publishGalleryFailureProbe(Context context, int mode);

    private static final class GalleryFailureProvider extends android.content.ContentProvider {
        private static final android.net.Uri ROW =
                android.net.Uri.parse("content://dev.lutinrs.test-only-gallery/row/42");
        final IllegalStateException primary = new IllegalStateException("fixture open rejected");
        final IllegalArgumentException secondary = new IllegalArgumentException("fixture cleanup rejected");
        final int mode;
        final java.io.File path;
        int inserted;
        int opened;
        int updated;
        int deleted;
        android.os.ParcelFileDescriptor fd;

        GalleryFailureProvider(int mode, java.io.File path) { this.mode = mode; this.path = path; }
        @Override public boolean onCreate() { return true; }
        @Override public String getType(android.net.Uri uri) { throw new AssertionError("unexpected type"); }
        @Override public android.database.Cursor query(android.net.Uri uri, String[] p, String s, String[] a, String o) {
            throw new AssertionError("unexpected query");
        }
        @Override public android.net.Uri insert(android.net.Uri uri, android.content.ContentValues values) {
            if (!android.provider.MediaStore.Images.Media.getContentUri("external_primary").equals(uri)
                    || values == null || !Integer.valueOf(1).equals(values.getAsInteger("is_pending"))
                    || inserted++ != 0)
                throw new AssertionError("wrong pending insertion");
            return ROW;
        }
        @Override public android.os.ParcelFileDescriptor openFile(android.net.Uri uri, String access)
                throws java.io.FileNotFoundException {
            if (!ROW.equals(uri) || !"wt".equals(access) || opened++ != 0 || inserted != 1)
                throw new AssertionError("wrong row open");
            if (mode == 0) throw primary;
            fd = android.os.ParcelFileDescriptor.open(path, mode == 1
                    ? android.os.ParcelFileDescriptor.MODE_READ_ONLY
                    : android.os.ParcelFileDescriptor.MODE_READ_WRITE);
            return fd;
        }
        @Override public int update(android.net.Uri uri, android.content.ContentValues values, String s, String[] a) {
            if (mode != 2 || !ROW.equals(uri) || s != null || a != null || fd.getFileDescriptor().valid()
                    || values == null || !Integer.valueOf(0).equals(values.getAsInteger("is_pending"))
                    || updated++ != 0 || opened != 1)
                throw new AssertionError("wrong or premature publication");
            return 0;
        }
        @Override public int delete(android.net.Uri uri, String s, String[] a) {
            if (!ROW.equals(uri) || s != null || a != null || opened != 1
                    || (fd != null && fd.getFileDescriptor().valid()) || deleted++ != 0)
                throw new AssertionError("wrong or premature deletion");
            if (mode != 2) throw secondary;
            return 1;
        }
    }

    private static void checkGalleryRollback(Context context) throws IOException {
        for (int mode = 0; mode < 3; ++mode) {
            java.io.File path = java.io.File.createTempFile("gallery-rollback-", ".bin", context.getCacheDir());
            GalleryFailureProvider provider = new GalleryFailureProvider(mode, path);
            final android.content.ContentResolver wrapped = android.content.ContentResolver.wrap(provider);
            Context isolated = new android.content.ContextWrapper(context) {
                @Override public android.content.ContentResolver getContentResolver() { return wrapped; }
            };
            try {
                int status = publishGalleryFailureProbe(isolated, mode);
                if (mode == 0 || status != 0)
                    throw new IllegalStateException("wrong rollback result " + mode + "/" + status);
            } catch (IllegalStateException error) {
                if (mode != 0 || error != provider.primary) throw error;
            } finally {
                try {
                    if (provider.fd != null && provider.fd.getFileDescriptor().valid()) provider.fd.close();
                } finally {
                    if (!path.delete()) throw new IllegalStateException("fixture private file remained");
                }
            }
            if (provider.inserted != 1 || provider.opened != 1 || provider.deleted != 1
                    || provider.updated != (mode == 2 ? 1 : 0))
                throw new IllegalStateException("incorrect rollback sequence " + mode);
        }
    }

    private static native int publishGalleryProbe(Context context, byte[] input, int length, byte[] uri);
    private static native int offerGalleryReceiptProbe(Activity activity, boolean last);
    private static native int publishGalleryRangeProbe(Context context, int fd, int length, byte[] uri);

    private void checkGalleryPublication(final AudioFocusFixtureActivity foreground) throws IOException {
        Context context = foreground.getApplicationContext();
        java.io.ByteArrayOutputStream buffer = new java.io.ByteArrayOutputStream();
        android.graphics.Bitmap bitmap = android.graphics.Bitmap.createBitmap(
                2, 2, android.graphics.Bitmap.Config.ARGB_8888);
        try {
            bitmap.eraseColor(0xff123456);
            if (!bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, buffer))
                throw new IllegalStateException("could not encode gallery fixture");
        } finally {
            bitmap.recycle();
        }
        byte[] expected = buffer.toByteArray();
        byte[] uriBuffer = new byte[16384];
        int count = publishGalleryProbe(context, expected, expected.length, uriBuffer);
        checkPublishedGalleryRow(context, expected, uriBuffer, count, foreground, "Pictures/");

        java.io.File staged = java.io.File.createTempFile("gallery-source-", ".bin", context.getCacheDir());
        try {
            try (java.io.FileOutputStream stream = new java.io.FileOutputStream(staged)) {
                stream.write(new byte[] {11, 12, 13});
                stream.write(expected);
                stream.write(new byte[] {14, 15});
            }
            try (android.os.ParcelFileDescriptor source = android.os.ParcelFileDescriptor.open(
                    staged, android.os.ParcelFileDescriptor.MODE_READ_ONLY)) {
                try {
                    android.system.Os.lseek(source.getFileDescriptor(), 1, OsConstants.SEEK_SET);
                    int written = publishGalleryRangeProbe(context, source.getFd(), expected.length, uriBuffer);
                    checkPublishedGalleryRow(context, expected, uriBuffer, written, null, "Pictures/LutinRS Test 写真/");
                    if (android.system.Os.lseek(source.getFileDescriptor(), 0, OsConstants.SEEK_CUR) != 1)
                        throw new IllegalStateException("source cursor changed");
                } catch (ErrnoException failure) {
                    throw new IOException(failure);
                }
            }
        } finally {
            if (!staged.delete()) throw new IllegalStateException("gallery fixture source remained");
        }
    }

    private void checkPublishedGalleryRow(Context context, byte[] expected, byte[] uriBuffer, int count,
            final AudioFocusFixtureActivity foreground, String relativePath) throws IOException {
        if (count <= 0) throw new IllegalStateException("gallery publication failed: " + count);
        android.net.Uri uri = android.net.Uri.parse(new String(
                uriBuffer, 0, count, java.nio.charset.StandardCharsets.UTF_8));
        android.content.ContentResolver resolver = context.getContentResolver();
        try {
            try (android.database.Cursor row = resolver.query(uri,
                    new String[] {"is_pending", "mime_type", "relative_path"}, null, null, null)) {
                if (row == null || !row.moveToFirst() || row.getInt(0) != 0
                        || !"image/png".equals(row.getString(1))
                        || !relativePath.equals(row.getString(2)) || row.moveToNext())
                    throw new IllegalStateException("wrong publication state");
            }
            if (foreground != null) {
                runOnMainSync(new Runnable() {
                    @Override public void run() { checkGalleryOfferTwice(foreground, uri); }
                });
            }
            try (java.io.InputStream source = resolver.openInputStream(uri)) {
                if (source == null) throw new IllegalStateException("gallery row has no input stream");
                for (byte wanted : expected) {
                    if (source.read() != (wanted & 255))
                        throw new IllegalStateException("published bytes changed");
                }
                if (source.read() != -1) throw new IllegalStateException("unexpected trailing bytes");
            }
        } finally {
            if (resolver.delete(uri, null, null) != 1)
                throw new IllegalStateException("failed to remove fixture row");
        }
    }

    private static void checkGalleryOfferTwice(AudioFocusFixtureActivity activity, android.net.Uri expected) {
        if (!activity.hasWindowFocus()) throw new IllegalStateException("gallery chooser is not foreground");
        final int read = android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION;
        activity.captureOwnAttachmentChooser = true;
        try {
            for (int i = 0; i < 2; ++i) {
                activity.capturedOwnAttachmentChooser = null;
                if (offerGalleryReceiptProbe(activity, i == 1) != 0)
                    throw new IllegalStateException("gallery receipt not offered");
                android.content.Intent chooser = activity.capturedOwnAttachmentChooser;
                if (chooser == null || !android.content.Intent.ACTION_CHOOSER.equals(chooser.getAction())
                        || chooser.getComponent() != null || chooser.getPackage() != null || chooser.getFlags() != read)
                    throw new IllegalStateException("wrong gallery chooser envelope");
                android.content.Intent send = chooser.getParcelableExtra(
                        android.content.Intent.EXTRA_INTENT, android.content.Intent.class);
                if (send == null || !android.content.Intent.ACTION_SEND.equals(send.getAction())
                        || send.getComponent() != null || send.getPackage() != null
                        || !"image/png".equals(send.getType()) || send.getFlags() != read
                        || !expected.equals(send.getParcelableExtra(android.content.Intent.EXTRA_STREAM, android.net.Uri.class)))
                    throw new IllegalStateException("wrong gallery chooser binary payload");
                for (android.content.ClipData clip : new android.content.ClipData[] {
                        chooser.getClipData(), send.getClipData()}) {
                    if (clip == null || clip.getItemCount() != 1 || !expected.equals(clip.getItemAt(0).getUri()))
                        throw new IllegalStateException("wrong gallery chooser clip");
                }
            }
        } finally {
            activity.captureOwnAttachmentChooser = false;
            activity.capturedOwnAttachmentChooser = null;
        }
    }

    private static native int verifyBoundedPreferenceString(Activity activity, boolean wrongType);

    private static void checkBoundedPreferenceString(Activity activity) {
        android.content.SharedPreferences prefs = activity.getSharedPreferences(
                "lutinrs-ci-preference-string", Context.MODE_PRIVATE);
        try {
            prefs.edit().clear().putString("value", new String(new char[] {0x754c, 0xd83e, 0xdd80}))
                    .putString("empty", "").putInt("integer", 1).apply();
            if (verifyBoundedPreferenceString(activity, false) != 0)
                throw new IllegalStateException("bounded native preference value read failed");
            try {
                verifyBoundedPreferenceString(activity, true);
                throw new IllegalStateException("wrong preference type did not throw");
            } catch (ClassCastException expected) {
                // Android's original exception crossed the Rust JNI boundary.
            }
        } finally {
            prefs.edit().clear().apply();
        }
    }

    private static native int workerPreferenceListenerPhase(Activity activity, int stage);
    private static native int commitWorkerPreference(Activity activity, int stage);

    private void checkWorkerPreferenceListener(final Activity activity) {
        final int[] result = {-1};
        try {
            runOnMainSync(new Runnable() {
                @Override public void run() { result[0] = workerPreferenceListenerPhase(activity, 0); }
            });
            if (result[0] != 0 || commitWorkerPreference(activity, 1) != 0)
                throw new IllegalStateException("worker preference install or ordinary commit failed");
            waitForIdleSync();
            runOnMainSync(new Runnable() {
                @Override public void run() { result[0] = workerPreferenceListenerPhase(activity, 1); }
            });
            if (result[0] != 0) throw new IllegalStateException("worker commit did not reach main listener");

            runOnMainSync(new Runnable() {
                @Override public void run() {
                    final int[] queuedCommit = {-1};
                    Thread worker = new Thread(new Runnable() {
                        @Override public void run() { queuedCommit[0] = commitWorkerPreference(activity, 2); }
                    }, "disposable-pref-commit");
                    worker.start();
                    try {
                        worker.join(2500);
                    } catch (InterruptedException failure) {
                        Thread.currentThread().interrupt();
                        result[0] = -2;
                        return;
                    }
                    if (worker.isAlive() || queuedCommit[0] != 0) {
                        result[0] = -3;
                        return;
                    }
                    // The main Looper cannot dispatch the pending change
                    // until this Runnable returns. Retire the listener first.
                    result[0] = workerPreferenceListenerPhase(activity, 2);
                }
            });
            if (result[0] != 0 || commitWorkerPreference(activity, 3) != 0)
                throw new IllegalStateException("worker preference pre-delivery close failed " + result[0]);
            waitForIdleSync();
            runOnMainSync(new Runnable() {
                @Override public void run() { result[0] = workerPreferenceListenerPhase(activity, 3); }
            });
            if (result[0] != 0) throw new IllegalStateException("late worker preference event escaped admission fence");
        } finally {
            runOnMainSync(new Runnable() {
                @Override public void run() { result[0] = workerPreferenceListenerPhase(activity, 4); }
            });
            if (result[0] != 0) throw new IllegalStateException("worker preference fixture cleanup failed");
        }
    }

    private static native int openDocumentTreeFixture(Activity activity);
    private static native int classifyDocumentTreeFixture(android.content.Intent intent, int code, int resultCode);

    private static boolean checkDocumentTreeFixture(AudioFocusFixtureActivity activity) {
        activity.captureDirectoryPicker = true;
        try {
            if (openDocumentTreeFixture(activity) != 0) return false;
            android.content.Intent picker = activity.capturedDirectoryPicker;
            if (picker == null || !android.content.Intent.ACTION_OPEN_DOCUMENT_TREE.equals(picker.getAction())
                    || picker.getType() != null || picker.getData() != null || picker.getCategories() != null
                    || picker.getExtras() != null || picker.getComponent() != null || picker.getPackage() != null
                    || picker.getFlags() != 0 || activity.capturedDirectoryRequestCode != 0xfffe)
                return false;
        } finally {
            activity.captureDirectoryPicker = false;
            activity.capturedDirectoryPicker = null;
        }
        android.content.Intent selected = new android.content.Intent().setData(android.net.Uri.parse(
                "content://fixture.storage/tree/primary%3APictures%2FApp"));
        int read = android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION;
        int write = android.content.Intent.FLAG_GRANT_WRITE_URI_PERMISSION;
        int prefix = android.content.Intent.FLAG_GRANT_PREFIX_URI_PERMISSION;
        int persist = android.content.Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION;
        if (classifyDocumentTreeFixture(selected, 0xfffd, Activity.RESULT_OK) != 1
                || classifyDocumentTreeFixture(selected, 0xfffe, Activity.RESULT_CANCELED) != 2
                || classifyDocumentTreeFixture(null, 0xfffe, Activity.RESULT_OK) != 3
                || classifyDocumentTreeFixture(selected, 0xfffe, Activity.RESULT_OK) != 4
                || classifyDocumentTreeFixture(selected.setFlags(read), 0xfffe, Activity.RESULT_OK) != 8
                || classifyDocumentTreeFixture(selected.setFlags(read | write | prefix | persist),
                        0xfffe, Activity.RESULT_OK) != 15)
            return false;
        for (String uri : new String[] {"file:///tree/x", "content://fixture.storage/tree/root/document/child",
                "content://fixture.storage/tree/%z", "content://fixture.storage/tree/"
                    + new String(new char[4097]).replace('\0', 'x')}) {
            if (classifyDocumentTreeFixture(selected.setData(android.net.Uri.parse(uri)),
                    0xfffe, Activity.RESULT_OK) != 3) return false;
        }
        return true;
    }

    private static native int verifyPrivatePreferenceListener(Activity activity);
    private static native int verifyViewHaptics(android.view.View recording, android.view.View detached, Object wrong);
    private static final class RecordingHapticView extends android.view.View {
        final int[] requests = {-1, -1};
        int calls;
        RecordingHapticView(Context context) { super(context); }
        @Override public boolean performHapticFeedback(int feedback) {
            if (calls >= requests.length) throw new IllegalStateException("duplicate fixture haptic");
            requests[calls++] = feedback;
            // Do not call the platform backend or perform any real haptic.
            return calls == 1;
        }
    }

    private static void checkViewHaptics(Activity foreground) {
        RecordingHapticView recording = new RecordingHapticView(foreground);
        android.view.View detached = new android.view.View(foreground);
        detached.setHapticFeedbackEnabled(false);
        if (verifyViewHaptics(recording, detached, new Object()) != 0
                || recording.calls != 2
                || recording.requests[0] != android.view.HapticFeedbackConstants.SEGMENT_TICK
                || recording.requests[1] != android.view.HapticFeedbackConstants.REJECT)
            throw new IllegalStateException("Rust semantic View haptic contract disagrees with Android");
    }

    private static native int verifyFloatArrayRegion(float[] values, float[] empty);
    private static native int verifyLongArrayRegion(long[] values, Object wrong);
    private static native int verifyIntArrayRegion(int[] values, Object wrong);
    private static native int verifyShortArrayRegion(short[] values, Object wrong);
    private static native int verifyCharArrayRegion(char[] values, Object wrong);
    private static native int verifyBooleanArrayRegion(boolean[] values, Object wrong);
    private static native int verifyLocalIntArray(int[] values, Object wrong);
    private static native int verifyFloatBitsRegion(float[] values, Object wrong);
    private static native int verifyDoubleBitsRegion(double[] values, Object wrong);

    private static boolean compareOwnDisplayModes(Activity active) {
        android.view.Display display = active.getDisplay();
        if (display == null) return false;
        android.view.Display.Mode[] modes = display.getSupportedModes();
        if (modes.length == 0) return false;
        long expected = modes.length;
        for (android.view.Display.Mode mode : modes) {
            int[] row = {mode.getModeId(), mode.getPhysicalWidth(), mode.getPhysicalHeight(),
                    Float.floatToRawIntBits(mode.getRefreshRate())};
            for (int word : row) expected = (expected * 1000003L) ^ Integer.toUnsignedLong(word);
            float[] alternatives = mode.getAlternativeRefreshRates();
            expected = (expected * 1000003L) ^ alternatives.length;
            for (float rate : alternatives) {
                expected = (expected * 1000003L) ^ Integer.toUnsignedLong(Float.floatToRawIntBits(rate));
            }
        }
        return ownDisplayModeReceipt(active) == (expected & Long.MAX_VALUE);
    }

    private static native int hintOwnWindowPreallocation(Surface surface);
    private static native int postOwnWindowRedraw(Surface surface, boolean update);
    private static native int postOwnWindowUniform(Surface surface);

    private static int verifyOwnWindowRedraw() {
        try (android.media.ImageReader reader = android.media.ImageReader.newInstance(
                8, 6, android.graphics.PixelFormat.RGBA_8888, 2)) {
            Surface surface = reader.getSurface();
            if (hintOwnWindowPreallocation(surface) != 0) return 62;
            try (Image unexpected = reader.acquireNextImage()) {
                if (unexpected != null) return 63;
            }
            for (int frame = 0; frame < 3; frame++) {
                int left = 0, top = 0, right = 0, bottom = 0;
                if (frame < 2) {
                    int posted = postOwnWindowRedraw(surface, frame == 1);
                    if (posted >= 31) return posted;
                    if ((frame == 0 && posted != 1) || (frame == 1 && posted != 0)) return 40 + frame;
                } else {
                    int actual = postOwnWindowUniform(surface);
                    if (actual < 0) return 50 - actual;
                    left = actual & 15;
                    top = (actual >> 4) & 15;
                    right = (actual >> 8) & 15;
                    bottom = (actual >> 12) & 15;
                    if (left > 5 || top > 2 || right != 8 || bottom < 5 || bottom > 6) return 59;
                }
                Image image = reader.acquireNextImage();
                for (int poll = 0; image == null && poll < 100; poll++) {
                    android.os.SystemClock.sleep(5);
                    image = reader.acquireNextImage();
                }
                if (image == null) return 42 + frame;
                try (Image owned = image) {
                    if (owned.getWidth() != 8 || owned.getHeight() != 6) return 44;
                    Image.Plane[] planes = owned.getPlanes();
                    if (planes.length != 1 || planes[0].getPixelStride() != 4) return 45;
                    ByteBuffer bytes = planes[0].getBuffer();
                    int start = bytes.position();
                    for (int y = 0; y < 6; y++) {
                        for (int x = 0; x < 8; x++) {
                            int at = start + y * planes[0].getRowStride() + x * 4;
                            boolean uniform = frame == 2 && x >= left && x < right && y >= top && y < bottom;
                            boolean changed = frame >= 1 && x >= 2 && x < 5 && y >= 1 && y < 3;
                            boolean overlay = frame == 2 && x >= 6 && x < 8 && y >= 3 && y < 5;
                            int red = overlay ? 130 : uniform ? 90 : changed ? 50 : 10;
                            if (at + 3 >= bytes.limit() || (bytes.get(at) & 255) != red
                                    || (bytes.get(at + 1) & 255) != red + 10
                                    || (bytes.get(at + 2) & 255) != red + 20
                                    || (bytes.get(at + 3) & 255) != 255) return 46 + frame;
                        }
                    }
                }
            }
        }
        return 0;
    }

    private static native int checkSurfaceTextureProducer(Object texture, Object wrong);

    private static int verifySurfaceTextureProducer() {
        SurfaceTexture texture = new SurfaceTexture(false);
        try {
            texture.setDefaultBufferSize(14, 10);
            int observed = checkSurfaceTextureProducer(texture, new Object());
            if (observed != 0) return observed;
            // Rust released the native producer and wrapper references.
            // Java's original detached consumer must still be usable.
            Surface owner = new Surface(texture);
            try {
                return owner.isValid() ? 0 : 6;
            } finally {
                owner.release();
            }
        } finally {
            texture.release();
        }
    }

    private static long packedStabilizationModes(int[] modes) {
        if (modes == null) return 0L;
        if (modes.length > 8) throw new IllegalStateException("fixture stabilization modes exceed cap");
        long packed = 0;
        for (int i = 0; i < modes.length; i++) {
            if (modes[i] < 0 || modes[i] > 255)
                throw new IllegalStateException("fixture stabilization mode does not fit a byte");
            packed |= ((long) modes[i]) << (8 * i);
        }
        return packed;
    }

    private int verifyConfiguredCamera() throws CameraAccessException {
        CameraManager manager = getTargetContext().getSystemService(CameraManager.class);
        if (manager == null) return 21;
        String[] fixtures = manager.getCameraIdList();
        if (fixtures.length != 1) return fixtures.length == 0 ? 22 : 23;
        // A single, non-removable emulated camera has a canonical numeric ID.
        // Test-only selection; the library never enumerates devices.
        String fixture = fixtures[0];
        if (!fixture.matches("0|[1-9][0-9]{0,4}")) return 24;
        int id = Integer.parseInt(fixture);
        int topology = verifyLogicalCamera(id, manager.getCameraCharacteristics(fixture).getPhysicalCameraIds().size());
        if (topology != 0) return topology;
        boolean advertised = false;
        for (java.util.Set<String> group : manager.getConcurrentCameraIds()) {
            if (group.contains(fixture) && group.contains("lutinrs-absent-camera")) advertised = true;
        }
        int pair = verifyNativeCameraPair(getTargetContext(), id, advertised);
        if (pair != 0) return pair;
        android.hardware.camera2.params.MandatoryStreamCombination[] rows =
                manager.getCameraCharacteristics(fixture).get(
                        android.hardware.camera2.CameraCharacteristics.SCALER_MANDATORY_CONCURRENT_STREAM_COMBINATIONS);
        int observed = verifyMandatoryCameraStreams(getTargetContext(), id, rows == null ? -1 : rows.length);
        if (observed != 0) return observed;
        android.hardware.camera2.CameraCharacteristics characteristics = manager.getCameraCharacteristics(fixture);
        Integer ae = characteristics.get(android.hardware.camera2.CameraCharacteristics.CONTROL_MAX_REGIONS_AE);
        Integer awb = characteristics.get(android.hardware.camera2.CameraCharacteristics.CONTROL_MAX_REGIONS_AWB);
        Integer af = characteristics.get(android.hardware.camera2.CameraCharacteristics.CONTROL_MAX_REGIONS_AF);
        android.util.Range<Integer> compensation = characteristics.get(
                android.hardware.camera2.CameraCharacteristics.CONTROL_AE_COMPENSATION_RANGE);
        android.util.Rational step = characteristics.get(
                android.hardware.camera2.CameraCharacteristics.CONTROL_AE_COMPENSATION_STEP);
        int compensationStatus = verifyExposureCompensation(id,
                compensation == null ? 1 : compensation.getLower(),
                compensation == null ? 0 : compensation.getUpper(),
                step == null ? 0 : step.getNumerator(), step == null ? 0 : step.getDenominator());
        if (compensationStatus != 0) return compensationStatus;
        Boolean aeLock = characteristics.get(android.hardware.camera2.CameraCharacteristics.CONTROL_AE_LOCK_AVAILABLE);
        Boolean awbLock = characteristics.get(android.hardware.camera2.CameraCharacteristics.CONTROL_AWB_LOCK_AVAILABLE);
        int locks = verifyAutoLocks(id, aeLock == null ? -1 : aeLock ? 1 : 0,
                                   awbLock == null ? -1 : awbLock ? 1 : 0);
        if (locks != 0) return locks;
        int[] video = characteristics.get(android.hardware.camera2.CameraCharacteristics.CONTROL_AVAILABLE_VIDEO_STABILIZATION_MODES);
        int[] optical = characteristics.get(android.hardware.camera2.CameraCharacteristics.LENS_INFO_AVAILABLE_OPTICAL_STABILIZATION);
        int stabilization = verifyStabilization(id, video == null ? -1 : video.length,
            packedStabilizationModes(video), optical == null ? -1 : optical.length, packedStabilizationModes(optical));
        if (stabilization != 0) return stabilization;
        Float minimum = characteristics.get(android.hardware.camera2.CameraCharacteristics.LENS_INFO_MINIMUM_FOCUS_DISTANCE);
        Float hyperfocal = characteristics.get(android.hardware.camera2.CameraCharacteristics.LENS_INFO_HYPERFOCAL_DISTANCE);
        Integer calibration = characteristics.get(android.hardware.camera2.CameraCharacteristics.LENS_INFO_FOCUS_DISTANCE_CALIBRATION);
        int focus = verifyFocusLimits(id, minimum == null ? Float.NaN : minimum,
                hyperfocal == null ? Float.NaN : hyperfocal, calibration == null ? -1 : calibration);
        if (focus != 0) return focus;
        Integer colorFilter = characteristics.get(android.hardware.camera2.CameraCharacteristics.SENSOR_INFO_COLOR_FILTER_ARRANGEMENT);
        Integer white = characteristics.get(android.hardware.camera2.CameraCharacteristics.SENSOR_INFO_WHITE_LEVEL);
        android.hardware.camera2.params.BlackLevelPattern pattern = characteristics.get(
                android.hardware.camera2.CameraCharacteristics.SENSOR_BLACK_LEVEL_PATTERN);
        int[] black = {-1, -1, -1, -1};
        if (pattern != null) pattern.copyTo(black, 0);
        int rawLevels = verifyRawStaticLevels(id, colorFilter == null ? -1 : colorFilter,
                white == null ? -1 : white, black[0], black[1], black[2], black[3]);
        if (rawLevels != 0) return rawLevels;
        Integer poseReference = android.os.Build.VERSION.SDK_INT >= 28
                ? characteristics.get(android.hardware.camera2.CameraCharacteristics.LENS_POSE_REFERENCE) : null;
        float[] rotation = characteristics.get(android.hardware.camera2.CameraCharacteristics.LENS_POSE_ROTATION);
        float[] center = characteristics.get(android.hardware.camera2.CameraCharacteristics.LENS_POSE_TRANSLATION);
        if ((rotation != null && rotation.length != 4) || (center != null && center.length != 3)) return 807;
        int lensPose = verifyLensPose(id, poseReference == null ? -1 : poseReference,
                rotation == null ? 0 : rotation.length,
                rotation == null ? 0 : rotation[0], rotation == null ? 0 : rotation[1],
                rotation == null ? 0 : rotation[2], rotation == null ? 0 : rotation[3],
                center == null ? 0 : center.length,
                center == null ? 0 : center[0], center == null ? 0 : center[1], center == null ? 0 : center[2]);
        if (lensPose != 0) return lensPose;
        int[] patterns = characteristics.get(android.hardware.camera2.CameraCharacteristics.SENSOR_AVAILABLE_TEST_PATTERN_MODES);
        if (patterns == null) {
            int matched = verifySensorTestPattern(id, -1, -1, -1);
            if (matched != 0) return matched;
        } else {
            if (patterns.length == 0 || patterns.length > 64) return 195;
            for (int i = 0; i < patterns.length; i++) {
                int matched = verifySensorTestPattern(id, patterns.length, i, patterns[i]);
                if (matched != 0) return matched;
            }
        }
        return verifyStaticCameraMetadata(id, ae == null ? -1 : ae,
                awb == null ? -1 : awb, af == null ? -1 : af);
    }

    private String documentGrantPhase;
    private boolean proximityFixture;
    private boolean ambientLightFixture;
    private boolean pressureFixture;
    private boolean gallerySharesheetFixture;
    private boolean magneticFieldFixture;
    private boolean humidityFixture;
    private boolean ambientTemperatureFixture;
    private boolean liveAudioFocusFixture;
    private boolean backFixture;
    private boolean predictiveGestureFixture;
    private static native Object makeSyntheticPredictiveBack(ClassLoader loader);
    private static native int predictiveBackPhases();
    private static native void setPredictiveGestureFixture(boolean active);
    private static native int predictiveGestureObservation(int phase);
    private static native int installPredictiveBack(Activity activity, ClassLoader loader);
    private static native int installOwnBack(Activity activity, ClassLoader loader);
    private static native int prepareDormantBack(Activity activity, ClassLoader loader);
    private static native int activateRetiredBack();
    private static native int verifyActivityWindowSnapshot(Object activity, int sdkBits);
    private static native int uninstallOwnBack();
    private static native int dropOwnBackWithPending(Activity activity);
    private static native int ownBackDeliveries();
    private static native int ownBackClassBindings();
    private static native AudioManager.OnAudioFocusChangeListener newLiveAudioFocusFixture(ClassLoader loader);
    private static native long readClipboardImageOffer(Activity activity);
    private static native int checkImagePasteUri(Activity activity, long previousTime);
    private static native int checkBoundedPlainPaste(Activity activity, int scenario);
    private static native int copySensitiveClipboardFixture(Activity activity, boolean sensitive);
    private static native int checkPrivateShareProvider(Activity activity);
    private static native int checkPrivateSharePath(Activity activity);
    private static native int inspectIncomingImageShare(android.content.Intent intent);
    private static native int checkBoundedIntentCaption(android.content.Intent intent, int units);

    private static boolean verifyBoundedIntentCaption() {
        android.content.Intent caption = new android.content.Intent(android.content.Intent.ACTION_SEND);
        String key = android.content.Intent.EXTRA_TEXT;
        if (checkBoundedIntentCaption(caption, 0) != 0) return false;
        caption.putExtra(key, "");
        if (checkBoundedIntentCaption(caption, 0) != 1) return false;
        caption.putExtra(key, "图🦀");
        if (checkBoundedIntentCaption(caption, 2) != 2 || checkBoundedIntentCaption(caption, 3) != 3)
            return false;
        caption.putExtra(key, 101);
        return checkBoundedIntentCaption(caption, 100) == 0;
    }
    private static native int inspectIncomingImageShares(android.content.Intent intent);
    private static native int inspectIncomingImageClip(android.content.Intent intent);

    private static boolean verifyIncomingImageClipContract() {
        final android.content.Intent share = new android.content.Intent(android.content.Intent.ACTION_SEND_MULTIPLE)
                .setType("image/*");
        if (inspectIncomingImageClip(share) != 2) return false;
        android.net.Uri one = android.net.Uri.parse("content://fixture.shared/one");
        android.net.Uri two = android.net.Uri.parse("content://fixture.shared/two");
        android.content.ClipData clip = android.content.ClipData.newRawUri("fixture", one);
        clip.addItem(new android.content.ClipData.Item(two));
        clip.addItem(new android.content.ClipData.Item(one));
        share.setClipData(clip);
        if (inspectIncomingImageClip(share) != 5) return false;
        share.putExtra(android.content.Intent.EXTRA_STREAM, "present but malformed");
        if (inspectIncomingImageClip(share) != 1) return false;
        android.content.Intent invalid = new android.content.Intent(android.content.Intent.ACTION_SEND_MULTIPLE)
                .setType("image/*");
        android.content.ClipData bad = android.content.ClipData.newRawUri("fixture", one);
        bad.addItem(new android.content.ClipData.Item("no URI"));
        invalid.setClipData(bad);
        return inspectIncomingImageClip(invalid) == 3;
    }

    private static android.content.Intent roundTripSyntheticIntent(android.content.Intent value) {
        android.os.Parcel parcel = android.os.Parcel.obtain();
        try {
            value.writeToParcel(parcel, 0);
            parcel.setDataPosition(0);
            return android.content.Intent.CREATOR.createFromParcel(parcel);
        } finally {
            parcel.recycle();
        }
    }

    private static boolean verifyParceledImageShareMetadata() {
        final String stream = android.content.Intent.EXTRA_STREAM;
        android.content.Intent single = new android.content.Intent(android.content.Intent.ACTION_SEND)
                .setType("image/png");
        single.putExtra(stream, android.net.Uri.parse("content://fixture.shared/%F0%9F%A6%80"));
        if (inspectIncomingImageShare(roundTripSyntheticIntent(single)) != 5) return false;

        android.content.Intent multiple = new android.content.Intent(android.content.Intent.ACTION_SEND_MULTIPLE)
                .setType("image/*");
        java.util.ArrayList<android.os.Parcelable> values = new java.util.ArrayList<>();
        values.add(android.net.Uri.parse("content://fixture.shared/one"));
        values.add(android.net.Uri.parse("content://fixture.shared/two"));
        values.add(android.net.Uri.parse("content://fixture.shared/one"));
        multiple.putParcelableArrayListExtra(stream, values);
        if (inspectIncomingImageShares(roundTripSyntheticIntent(multiple)) != 5) return false;

        values.set(1, new android.content.Intent("verification-only wrong Parcelable"));
        multiple.putParcelableArrayListExtra(stream, values);
        try {
            return inspectIncomingImageShares(roundTripSyntheticIntent(multiple)) == 3;
        } catch (android.os.BadParcelableException rejectedByTypedPlatform) {
            // The bridge leaves the platform's original typed decode
            // exception pending. Refusal must never yield a partial list.
            return true;
        }
    }

    private static boolean verifyIncomingImageSharesContract() {
        final android.content.Intent batch = new android.content.Intent(android.content.Intent.ACTION_SEND_MULTIPLE)
                .setType("image/*");
        if (inspectIncomingImageShares(batch) != 2) return false;
        java.util.ArrayList<android.os.Parcelable> items = new java.util.ArrayList<>();
        android.net.Uri first = android.net.Uri.parse("content://fixture.shared/one");
        android.net.Uri second = android.net.Uri.parse("content://fixture.shared/two");
        items.add(first);
        items.add(second);
        items.add(first);
        batch.putParcelableArrayListExtra(android.content.Intent.EXTRA_STREAM, items);
        if (inspectIncomingImageShares(batch) != 5) return false;
        items.set(1, new android.content.Intent("fixture.not-a-uri"));
        batch.putParcelableArrayListExtra(android.content.Intent.EXTRA_STREAM, items);
        if (inspectIncomingImageShares(batch) != 3) return false;
        items.clear();
        for (int i = 0; i < 9; i++) items.add(first);
        batch.putParcelableArrayListExtra(android.content.Intent.EXTRA_STREAM, items);
        return inspectIncomingImageShares(batch) == 4;
    }

    private static boolean verifyIncomingImageShareContract() {
        String key = android.content.Intent.EXTRA_STREAM;
        android.content.Intent image = new android.content.Intent(android.content.Intent.ACTION_SEND)
                .setType("image/png");
        if (inspectIncomingImageShare(image) != 2) return false;
        image.putExtra(key, android.net.Uri.parse("content://fixture.shared/%F0%9F%A6%80"));
        if (inspectIncomingImageShare(image) != 5) return false;
        image.putExtra(key, new android.content.Intent("fixture.wrong"));
        if (inspectIncomingImageShare(image) != 3) return false;
        image.putExtra(key, android.net.Uri.parse("file:///invalid"));
        if (inspectIncomingImageShare(image) != 3) return false;
        image.putExtra(key, android.net.Uri.parse("content://fixture.shared/" + new String(new char[4096]).replace('\0', 'x')));
        if (inspectIncomingImageShare(image) != 4) return false;
        return inspectIncomingImageShare(new android.content.Intent(android.content.Intent.ACTION_SEND_MULTIPLE)
                    .setType("image/png")) == 0;
    }
    private static native int checkOwnAttachmentChooser(Activity activity, boolean eligible);

    private static boolean checkOwnAttachmentChooserShape(AudioFocusFixtureActivity activity) {
        if (!activity.hasWindowFocus()) return false;
        int opens = ClipboardUriFixtureProvider.OPENS.get();
        activity.captureOwnAttachmentChooser = true;
        try {
            if (checkOwnAttachmentChooser(activity, false) != 0
                    || activity.capturedOwnAttachmentChooser != null) return false;
            if (checkOwnAttachmentChooser(activity, true) != 0) return false;
            android.content.Intent chooser = activity.capturedOwnAttachmentChooser;
            if (chooser == null || !android.content.Intent.ACTION_CHOOSER.equals(chooser.getAction())
                    || chooser.getComponent() != null || chooser.getPackage() != null
                    || chooser.getFlags() != android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION) return false;
            android.content.Intent send = chooser.getParcelableExtra(
                    android.content.Intent.EXTRA_INTENT, android.content.Intent.class);
            if (send == null || !android.content.Intent.ACTION_SEND.equals(send.getAction())
                    || send.getComponent() != null || send.getPackage() != null
                    || !"image/png".equals(send.getType())
                    || send.getFlags() != android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION) return false;
            android.net.Uri expected = android.net.Uri.parse(
                    "content://dev.lutinrs.runnable.fixture.clipboard/%6fne-synthetic-uri");
            android.net.Uri extra = send.getParcelableExtra(android.content.Intent.EXTRA_STREAM, android.net.Uri.class);
            android.content.ClipData payload = send.getClipData(), envelope = chooser.getClipData();
            return expected.equals(extra)
                && payload != null && payload.getItemCount() == 1 && expected.equals(payload.getItemAt(0).getUri())
                && envelope != null && envelope.getItemCount() == 1 && expected.equals(envelope.getItemAt(0).getUri())
                && ClipboardUriFixtureProvider.OPENS.get() == opens;
        } finally {
            activity.captureOwnAttachmentChooser = false;
            activity.capturedOwnAttachmentChooser = null;
        }
    }
    private boolean disposableClipboardFixture;
    private String notificationLedgerFixture;
    private static native int notificationLedgerAction(Context context, int stage, int smallIcon);

    private static final int NOTIFICATION_FIXTURE_ID = 0x4c520135;
    private static final int NOTIFICATION_FIXTURE_OTHER_ID = 0x4c520136;
    private static final String NOTIFICATION_FIXTURE_CHANNEL = "lutinrs.ci.ledger";

    private void notificationFixtureAction(Context context, int stage) {
        final int[] status = {-99};
        runOnMainSync(new Runnable() {
            @Override public void run() {
                status[0] = notificationLedgerAction(context, stage, android.R.drawable.ic_dialog_info);
            }
        });
        if (status[0] != 0)
            throw new IllegalStateException("Rust notification fixture stage " + stage + ": " + status[0]);
    }

    private static android.app.Notification awaitOwnNotification(
            android.app.NotificationManager manager, int id, String expected) throws InterruptedException {
        final long limit = android.os.SystemClock.elapsedRealtime() + 3500;
        do {
            android.service.notification.StatusBarNotification found = null;
            for (android.service.notification.StatusBarNotification item : manager.getActiveNotifications()) {
                if (item.getId() == id && item.getTag() == null) {
                    if (found != null) throw new IllegalStateException("duplicate fixture ledger entry");
                    found = item;
                }
            }
            if (expected == null) {
                if (found == null) return null;
            } else if (found != null) {
                android.app.Notification item = found.getNotification();
                if (NOTIFICATION_FIXTURE_CHANNEL.equals(item.getChannelId())
                        && android.text.TextUtils.equals(expected,
                            item.extras.getCharSequence(android.app.Notification.EXTRA_TEXT))) return item;
            }
            Thread.sleep(25);
        } while (android.os.SystemClock.elapsedRealtime() < limit);
        throw new IllegalStateException("notification ledger did not converge");
    }

    private static boolean isOwnActivityTap(Context context, android.app.PendingIntent token) {
        return token != null && token.isActivity() && token.isImmutable()
                && context.getPackageName().equals(token.getCreatorPackage());
    }

    private void checkAlreadyGrantedNotificationCallback(Context context) throws InterruptedException {
        AudioFocusFixtureActivity fixture = (AudioFocusFixtureActivity) startActivitySync(
                new android.content.Intent(context, AudioFocusFixtureActivity.class)
                        .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK));
        try {
            if (!fixture.awaitWindowFocus())
                throw new IllegalStateException("permission Activity did not gain focus");
            int[] start = {-1};
            runOnMainSync(new Runnable() {
                @Override public void run() {
                    start[0] = fixture.startNotificationPermissionFixture();
                }
            });
            if (start[0] != 0 || !fixture.awaitNotificationPermission())
                throw new IllegalStateException("previously granted permission callback did not arrive: " + start[0]);
            boolean[] matches = {false};
            runOnMainSync(new Runnable() {
                @Override public void run() {
                    matches[0] = fixture.notificationPermissionMatches();
                }
            });
            if (!matches[0])
                throw new IllegalStateException("permission callback code or contents did not match");
        } finally {
            runOnMainSync(new Runnable() {
                @Override public void run() {
                    fixture.finish();
                }
            });
            if (!fixture.awaitDestroyed())
                throw new IllegalStateException("permission fixture Activity did not close");
        }
    }

    private static native int beginGeneratedPermissionFixture(Activity activity);
    private static native int generatedPermissionFixtureStatus();

    private void checkGeneratedNotificationCallback(Context context) {
        final Activity fixture = startActivitySync(new android.content.Intent()
                .setClassName(context, "dev.lutinrs.runnable.CloudPermissionActivity")
                .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK));
        try {
            final int[] start = {-1};
            runOnMainSync(new Runnable() {
                @Override public void run() {
                    start[0] = beginGeneratedPermissionFixture(fixture);
                }
            });
            if (start[0] != 0)
                throw new IllegalStateException("generated permission request did not start: " + start[0]);
            long deadline = android.os.SystemClock.elapsedRealtime() + 6000;
            int status;
            while ((status = generatedPermissionFixtureStatus()) == 5
                    && android.os.SystemClock.elapsedRealtime() < deadline) {
                android.os.SystemClock.sleep(20);
            }
            waitForIdleSync();
            if (status != 7 || generatedPermissionFixtureStatus() != 7
                    || context.checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS)
                            != android.content.pm.PackageManager.PERMISSION_GRANTED) {
                throw new IllegalStateException("generated permission callback did not match: " + status);
            }
        } finally {
            runOnMainSync(new Runnable() {
                @Override public void run() {
                    fixture.finish();
                }
            });
            waitForIdleSync();
        }
    }

    private static final String ROUTE_EXTRA = "lutinrs.ci.warm_route";
    private static native int warmNotificationRouteStatus();
    private static native int attemptCallerRetentionOutsideCallback(Activity held, android.content.Intent alternate);

    private void checkWarmNotificationRoute(Context context, android.app.NotificationManager manager)
            throws Exception {
        final String target = "dev.lutinrs.runnable.CloudPermissionActivity";
        final int id = NOTIFICATION_FIXTURE_ID + 2;
        final Activity held = startActivitySync(new android.content.Intent()
                .setClassName(context, target).putExtra(ROUTE_EXTRA, 7)
                .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK));
        android.app.PendingIntent token = null;
        try {
            boolean[] ready = {false};
            long limit = android.os.SystemClock.elapsedRealtime() + 4000;
            do {
                runOnMainSync(new Runnable() {
                    @Override public void run() {
                        ready[0] = held.hasWindowFocus()
                                && held.getIntent().getIntExtra(ROUTE_EXTRA, -1) == 7;
                    }
                });
                if (ready[0]) break;
                android.os.SystemClock.sleep(20);
            } while (android.os.SystemClock.elapsedRealtime() < limit);
            if (!ready[0] || warmNotificationRouteStatus() != 0)
                throw new IllegalStateException("warm route fixture was not initially ready");
            runOnMainSync(new Runnable() {
                @Override public void run() {
                    android.content.Intent original = held.getIntent();
                    android.app.ComponentCaller caller = held.getCaller();
                    boolean refused = false;
                    try {
                        attemptCallerRetentionOutsideCallback(held,
                                new android.content.Intent(original).putExtra(ROUTE_EXTRA, 0x5678));
                    } catch (IllegalStateException expected) {
                        refused = true;
                    }
                    if (!refused || held.getIntent() != original || held.getCaller() != caller)
                        throw new IllegalStateException("out-of-callback caller guard changed state or did not refuse");
                }
            });
            notificationFixtureAction(context, 8);
            token = awaitOwnNotification(manager, id, "synthetic warm route").contentIntent;
            if (!isOwnActivityTap(context, token))
                throw new IllegalStateException("unexpected warm route token ownership");
            token.send();
            limit = android.os.SystemClock.elapsedRealtime() + 5000;
            int status;
            while ((status = warmNotificationRouteStatus()) == 0
                    && android.os.SystemClock.elapsedRealtime() < limit) {
                android.os.SystemClock.sleep(20);
            }
            waitForIdleSync();
            final boolean[] updated = {false};
            runOnMainSync(new Runnable() {
                @Override public void run() {
                    // This is the retained original Activity instance, not a later lookup.
                    updated[0] = !held.isFinishing() && !held.isDestroyed()
                            && held.getIntent().getIntExtra(ROUTE_EXTRA, -1) == 0x1234
                            && held.getCaller() != null
                            && context.getPackageName().equals(held.getCaller().getPackage());
                }
            });
            if (status != 1 || warmNotificationRouteStatus() != 1 || !updated[0])
                throw new IllegalStateException("warm route did not reach the original instance: " + status);
        } finally {
            if (token != null) token.cancel();
            manager.cancel(id);
            runOnMainSync(new Runnable() {
                @Override public void run() {
                    held.finish();
                }
            });
            waitForIdleSync();
        }
    }

    private void runNotificationLedgerFixture() {
        Bundle result = new Bundle();
        int code = Activity.RESULT_CANCELED;
        try {
            System.loadLibrary("lutinrs_runnable_demo");
            Context context = getTargetContext();
            android.app.NotificationManager manager =
                    context.getSystemService(android.app.NotificationManager.class);
            if (manager == null) throw new IllegalStateException("no own notification service");
            if ("denied".equals(notificationLedgerFixture)) {
                if (manager.areNotificationsEnabled()) throw new IllegalStateException("fixture permission not denied");
                notificationFixtureAction(context, 0);
                awaitOwnNotification(manager, NOTIFICATION_FIXTURE_ID, null);
                result.putString("lutinrs_notification_denied", "verified rejected synthetic post without an own ledger entry");
            } else if ("granted".equals(notificationLedgerFixture)) {
                if (!manager.areNotificationsEnabled()) throw new IllegalStateException("fixture permission not granted");
                try {
                    notificationFixtureAction(context, 1);
                    android.app.NotificationChannel channel = manager.getNotificationChannel(NOTIFICATION_FIXTURE_CHANNEL);
                    if (channel == null || channel.getImportance() != android.app.NotificationManager.IMPORTANCE_MIN)
                        throw new IllegalStateException("fixture channel is not quiet");
                    final int flag = android.app.Notification.FLAG_ONLY_ALERT_ONCE;
                    final String expanded = "Synthetic expanded notification\n第二行 ✓";
                    android.app.Notification ordinary = awaitOwnNotification(manager, NOTIFICATION_FIXTURE_ID, "synthetic first");
                    if ((ordinary.flags & flag) != 0 || ordinary.extras.containsKey(android.app.Notification.EXTRA_BIG_TEXT))
                        throw new IllegalStateException("default ordinary notification changed its presentation");
                    notificationFixtureAction(context, 2);
                    android.app.Notification update = awaitOwnNotification(manager, NOTIFICATION_FIXTURE_ID, "synthetic replacement");
                    if ((update.flags & flag) == 0 || !android.text.TextUtils.equals(expanded,
                            update.extras.getCharSequence(android.app.Notification.EXTRA_BIG_TEXT)))
                        throw new IllegalStateException("replacement lost its alert flag or expanded text");
                    notificationFixtureAction(context, 7);
                    android.app.Notification plainRefresh = awaitOwnNotification(manager, NOTIFICATION_FIXTURE_ID, "synthetic default refresh");
                    if ((plainRefresh.flags & flag) != 0 || plainRefresh.extras.containsKey(android.app.Notification.EXTRA_BIG_TEXT))
                        throw new IllegalStateException("prior opt-in leaked into a default update");
                    notificationFixtureAction(context, 3);
                    awaitOwnNotification(manager, NOTIFICATION_FIXTURE_ID, null);

                    android.app.PendingIntent first = null, other = null, replacement = null;
                    try {
                        notificationFixtureAction(context, 4);
                        first = awaitOwnNotification(manager, NOTIFICATION_FIXTURE_ID, "synthetic tap first").contentIntent;
                        notificationFixtureAction(context, 5);
                        other = awaitOwnNotification(manager, NOTIFICATION_FIXTURE_OTHER_ID, "synthetic tap other").contentIntent;
                        notificationFixtureAction(context, 6);
                        android.app.Notification tapUpdate = awaitOwnNotification(manager, NOTIFICATION_FIXTURE_ID, "synthetic tap replacement");
                        replacement = tapUpdate.contentIntent;
                        if ((tapUpdate.flags & flag) == 0 || !android.text.TextUtils.equals(expanded,
                                    tapUpdate.extras.getCharSequence(android.app.Notification.EXTRA_BIG_TEXT))
                                || !isOwnActivityTap(context, first) || !isOwnActivityTap(context, other)
                                || !isOwnActivityTap(context, replacement) || first.equals(other)
                                || !first.equals(replacement)
                                || !other.equals(awaitOwnNotification(
                                    manager, NOTIFICATION_FIXTURE_OTHER_ID, "synthetic tap other").contentIntent))
                            throw new IllegalStateException("wrong own Activity tap token identity");
                    } finally {
                        if (first != null) first.cancel();
                        if (other != null) other.cancel();
                        if (replacement != null && !replacement.equals(first)) replacement.cancel();
                        manager.cancel(NOTIFICATION_FIXTURE_OTHER_ID);
                    }
                    checkWarmNotificationRoute(context, manager);
                    result.putString("lutinrs_intent_retain_caller",
                            "verified retained own callback caller and unchanged Activity state on out-of-callback refusal");
                    result.putString("lutinrs_notification_warm_rust", "verified a synthetic own token reached the same warm Activity and updated its Intent from Rust");
                    result.putString("lutinrs_notification_expanded_text", "verified exact expanded and collapsed text on own updates with unchanged plain defaults");
                    result.putString("lutinrs_notification_update_alert", "verified opted notification replacement flag and unchanged default on the own ledger");
                    result.putString("lutinrs_notification_activity_tap", "verified own immutable Activity tap tokens distinguish request codes and retain replacement identity without dispatch");
                } finally {
                    manager.cancel(NOTIFICATION_FIXTURE_ID);
                    manager.deleteNotificationChannel(NOTIFICATION_FIXTURE_CHANNEL);
                }
                result.putString("lutinrs_notification_ledger", "verified one own synthetic notification posted replaced and cancelled");
                checkAlreadyGrantedNotificationCallback(context);
                result.putString("lutinrs_permission_full_code",
                        "verified Android delivered the full permission request code for an already granted app permission");
                checkGeneratedNotificationCallback(context);
                result.putString("lutinrs_permission_generated_activity",
                        "verified framework permission callback dispatched directly to Rust through a generated Activity");
                result.putString("lutinrs_permission_reentrant_empty",
                        "verified a synchronous empty overlapping permission result and later completion of the original request");
                result.putString("lutinrs_permission_correlate",
                        "verified the Rust correlator distinguished the two actual permission request codes and their different outcomes");
                result.putString("lutinrs_permission_submit_pending",
                        "verified validated permission specs submitted exact live Android request codes");
            } else {
                throw new IllegalStateException("unknown notification fixture phase");
            }
            code = Activity.RESULT_OK;
        } catch (Throwable failure) {
            result.putString("error", failure.toString());
        }
        finish(code, result);
    }

    private static int verifyOwnSyntheticClipboardOffer(Activity activity) {
        if (!activity.hasWindowFocus()) return 1;
        android.content.ClipboardManager manager =
            activity.getSystemService(android.content.ClipboardManager.class);
        // Refuse to overwrite an existing clip, even in the disposable AVD.
        // This does not read or save the contents of that clip.
        if (manager == null) return 2;
        if (manager.getPrimaryClipDescription() != null) return 3;
        final String label = "lutinrs disposable clipboard metadata";
        try {
            manager.setPrimaryClip(new android.content.ClipData(
                    label, new String[] {"image/png"}, new android.content.ClipData.Item("synthetic fixture")));
            android.content.ClipDescription expected = manager.getPrimaryClipDescription();
            if (expected == null || expected.getTimestamp() <= 0) return 4;
            if (readClipboardImageOffer(activity) != expected.getTimestamp()) return 5;
            if (checkImagePasteUri(activity, expected.getTimestamp()) != 0) return 6;

            int opens = ClipboardUriFixtureProvider.OPENS.get();
            android.net.Uri ownUri = ClipboardUriFixtureProvider.URI;
            android.content.ClipData uriClip = new android.content.ClipData(
                    label, new String[] {"image/png"}, new android.content.ClipData.Item(ownUri));
            android.os.PersistableBundle descriptionFlags = new android.os.PersistableBundle();
            descriptionFlags.putBoolean(android.content.ClipDescription.EXTRA_IS_SENSITIVE, true);
            uriClip.getDescription().setExtras(descriptionFlags);
            manager.setPrimaryClip(uriClip);
            android.content.ClipDescription current = manager.getPrimaryClipDescription();
            if (current == null || current.getTimestamp() <= 1) return 7;
            if (checkImagePasteUri(activity, current.getTimestamp() - 1) != 1) return 8;
            if (checkImagePasteUri(activity, current.getTimestamp()) != 2) return 9;
            if (checkBoundedPlainPaste(activity, 1) != 0) return 14;
            if (ClipboardUriFixtureProvider.OPENS.get() != opens) return 10;
            manager.setPrimaryClip(android.content.ClipData.newPlainText(label, "A界🦀"));
            if (checkImagePasteUri(activity, 0) != 0) return 11;
            if (readClipboardImageOffer(activity) != -1) return 12;
            if (checkBoundedPlainPaste(activity, 0) != 0) return 15;
            android.text.SpannableString styled = new android.text.SpannableString("A界🦀");
            styled.setSpan(new android.text.style.StyleSpan(android.graphics.Typeface.BOLD),
                    0, 1, android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            manager.setPrimaryClip(android.content.ClipData.newPlainText(label, styled));
            android.content.ClipData styledClip = manager.getPrimaryClip();
            if (styledClip == null || !(styledClip.getItemAt(0).getText() instanceof android.text.Spanned)
                    || checkBoundedPlainPaste(activity, 0) != 0) return 17;
            manager.setPrimaryClip(android.content.ClipData.newPlainText(label, ""));
            if (checkBoundedPlainPaste(activity, 2) != 0) return 16;
            if (copySensitiveClipboardFixture(activity, true) != 0) return 18;
            android.content.ClipDescription sensitive = manager.getPrimaryClipDescription();
            if (sensitive == null || !android.text.TextUtils.equals(label, sensitive.getLabel())
                    || sensitive.getExtras() == null
                    || !sensitive.getExtras().getBoolean(android.content.ClipDescription.EXTRA_IS_SENSITIVE)
                    || checkBoundedPlainPaste(activity, 0) != 0) return 19;
            if (copySensitiveClipboardFixture(activity, false) != 0) return 20;
            android.content.ClipDescription ordinary = manager.getPrimaryClipDescription();
            if (ordinary == null || !android.text.TextUtils.equals(label, ordinary.getLabel())
                    || (ordinary.getExtras() != null
                        && ordinary.getExtras().containsKey(android.content.ClipDescription.EXTRA_IS_SENSITIVE))
                    || checkBoundedPlainPaste(activity, 0) != 0) return 21;
        } finally {
            android.content.ClipDescription current = manager.getPrimaryClipDescription();
            if (current != null && android.text.TextUtils.equals(current.getLabel(), label)) {
                manager.clearPrimaryClip();
            }
        }
        return manager.getPrimaryClipDescription() == null && readClipboardImageOffer(activity) == -1
                && checkBoundedPlainPaste(activity, 1) == 0 ? 0 : 13;
    }
    private static native void armLiveAudioFocusFixture(int handlerTid);
    private static native int liveAudioFocusPhase();
    private static native int verifyRustFocusOnlyRequest(Context context, ClassLoader loader);
    private static native int verifyNativeStreamUsage();
    private static native int verifyProximityFixture(Context context);
    private static native int verifyNativeWorkerSleep();
    private static native int verifyNativeCadence();
    private static native int verifyAmbientLightFixture(Context context);
    private static native int verifyMagneticFieldFixture(Context context, float resolution, int mode, boolean wake, int minimum);
    private static native int verifyPressureFixture(Context context);
    private static native int verifyHumidityFixture(Context context);
    private static native int verifyAmbientTemperatureFixture(Context context);

    @Override public void onCreate(Bundle arguments) {
        super.onCreate(arguments);
        notificationLedgerFixture = arguments == null ? null : arguments.getString("notificationLedgerFixture");
        documentGrantPhase = arguments == null ? null : arguments.getString("documentGrantPhase");
        fileAllocationFixture = arguments != null && "true".equals(arguments.getString("fileAllocationFixture"));
        String thermalSession = arguments == null ? null : arguments.getString("thermalCallbackFixture");
        if (thermalSession != null && thermalSession.matches("[1-9][0-9]{0,8}"))
            thermalCallbackFixture = Integer.parseInt(thermalSession);
        liveAudioFocusFixture = arguments != null && "true".equals(arguments.getString("liveAudioFocusFixture"));
        disposableClipboardFixture = arguments != null
                && "true".equals(arguments.getString("disposableClipboardFixture"));
        backFixture = arguments != null && "true".equals(arguments.getString("backFixture"));
        predictiveGestureFixture = arguments != null && "true".equals(arguments.getString("predictiveGestureFixture"));
        proximityFixture = arguments != null && "true".equals(arguments.getString("proximityFixture"));
        ambientLightFixture = arguments != null && "true".equals(arguments.getString("ambientLightFixture"));
        pressureFixture = arguments != null && "true".equals(arguments.getString("pressureFixture"));
        gallerySharesheetFixture = arguments != null && "true".equals(arguments.getString("gallerySharesheetFixture"));
        magneticFieldFixture = arguments != null && "true".equals(arguments.getString("magneticFieldFixture"));
        humidityFixture = arguments != null && "true".equals(arguments.getString("humidityFixture"));
        ambientTemperatureFixture = arguments != null && "true".equals(arguments.getString("ambientTemperatureFixture"));
        start();
    }

    private static void requireNoDocumentAccess(Context context) throws IOException {
        try (android.os.ParcelFileDescriptor ignored = context.getContentResolver()
                .openFileDescriptor(DocumentGrantClientFixture.DOCUMENT, "r")) {
            throw new IllegalStateException("private fixture URI was accessible without a grant");
        } catch (SecurityException expected) {
            // Only an OS authorization refusal satisfies this fixture gate.
        }
    }

    private long[] requestPhotoOwner(Context context, String command) throws InterruptedException {
        DocumentGrantClientFixture.resetPhotoOwner();
        startActivitySync(new android.content.Intent(context, DocumentGrantClientFixture.class)
                .putExtra("photoOwnerFixture", command)
                .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK));
        int status = DocumentGrantClientFixture.awaitFinished();
        if (status != 0) throw new IllegalStateException("photo owner " + command + " result: " + status);
        return DocumentGrantClientFixture.takePhotoIds();
    }

    private static native long readPrimaryMediaStoreGeneration(Context context, android.content.Intent expected);

    private static long checkedPrimaryMediaStoreGeneration(Context context) {
        String volume = android.provider.MediaStore.VOLUME_EXTERNAL_PRIMARY;
        for (int attempt = 0; attempt < 3; attempt++) {
            String version = android.provider.MediaStore.getVersion(context, volume);
            long before = android.provider.MediaStore.getGeneration(context, volume);
            long rust = readPrimaryMediaStoreGeneration(context,
                    new android.content.Intent().putExtra("mediaStoreVersion", version));
            long after = android.provider.MediaStore.getGeneration(context, volume);
            String finalVersion = android.provider.MediaStore.getVersion(context, volume);
            if (version.equals(finalVersion) && before == after) {
                if (rust != after)
                    throw new IllegalStateException("Rust MediaStore generation did not match the SDK: " + rust);
                return rust;
            }
        }
        throw new IllegalStateException("unable to obtain a stable MediaStore fixture observation");
    }

    private void checkPhotoOwnerWithoutGrant(Context context) throws InterruptedException {
        Exception primary = null;
        try {
            if (context.checkSelfPermission("android.permission.READ_MEDIA_IMAGES") !=
                            android.content.pm.PackageManager.PERMISSION_DENIED
                    || context.checkSelfPermission("android.permission.READ_MEDIA_VISUAL_USER_SELECTED") !=
                            android.content.pm.PackageManager.PERMISSION_DENIED) {
                throw new IllegalStateException("photo receiver unexpectedly has media permission");
            }
            long before = checkedPrimaryMediaStoreGeneration(context);
            long[] ids = requestPhotoOwner(context, "seed");
            if (ids == null) throw new IllegalStateException("photo owner did not return synthetic IDs");
            long after = checkedPrimaryMediaStoreGeneration(context);
            if (after <= before)
                throw new IllegalStateException("owner publication did not advance the media catalogue revision");
            android.net.Uri uri = android.provider.MediaStore.Images.Media.getContentUri(
                    android.provider.MediaStore.VOLUME_EXTERNAL_PRIMARY);
            String id = android.provider.MediaStore.Images.Media._ID;
            try (android.database.Cursor cursor = context.getContentResolver().query(uri,
                    new String[] {id}, id + " IN (?, ?)",
                    new String[] {Long.toString(ids[0]), Long.toString(ids[1])}, null)) {
                if (cursor == null || cursor.moveToFirst())
                    throw new IllegalStateException("ungranted receiver should see zero fixture rows");
            } catch (SecurityException denied) {
                // An explicit Android denial and an empty filtered result both hide the rows.
            }
        } catch (InterruptedException | RuntimeException failure) {
            primary = failure;
            throw failure;
        } finally {
            try {
                requestPhotoOwner(context, "clean");
            } catch (InterruptedException | RuntimeException cleanup) {
                if (primary == null) throw cleanup;
                primary.addSuppressed(cleanup);
            }
        }
    }

    private void runDocumentGrantPhase() {
        Bundle result = new Bundle();
        int code = Activity.RESULT_CANCELED;
        try {
            System.loadLibrary("lutinrs_runnable_demo");
            Context context = getTargetContext();
            if ("photoReselection".equals(documentGrantPhase)) {
                Exception primary = null;
                try {
                    if (PhotoReselectionFixture.rememberMediaGeneration(context, 0) != 0)
                        throw new IllegalStateException("Rust pre-publication generation missing");
                    long[] ids = requestPhotoOwner(context, "seed");
                    if (ids == null) throw new IllegalStateException("fixture IDs missing");
                    if (PhotoReselectionFixture.rememberMediaGeneration(context, 1) != 0)
                        throw new IllegalStateException("Rust post-publication generation missing");
                    PhotoReselectionFixture.run(this, context, ids, new PhotoReselectionFixture.FavoriteA() {
                        @Override public void update() throws InterruptedException {
                            requestPhotoOwner(context, "favoriteA");
                        }
                    });
                } catch (InterruptedException | RuntimeException failure) {
                    primary = failure;
                    throw failure;
                } finally {
                    PhotoReselectionFixture.clearMediaGenerations();
                    try {
                        requestPhotoOwner(context, "clean");
                    } catch (InterruptedException | RuntimeException cleanup) {
                        if (primary == null) throw cleanup;
                        primary.addSuppressed(cleanup);
                    }
                }
                result.putString("lutinrs_photo_reselection",
                        "verified two Rust callbacks and the ordinary partial readable set expands from A to A plus B");
                result.putString("lutinrs_visual_media_permissions",
                        "verified image and video stay denied while selected access changes from denied to granted");
                result.putString("lutinrs_visible_visual_media_pages",
                        "verified fresh Rust one-row ID pages match the ordinary visible set before and after selection");
                result.putString("lutinrs_listed_visual_media_read",
                        "verified exact SDK bytes from listed partial-access rows with budget and destination bounds");
                result.putString("lutinrs_listed_visual_media_thumbnail",
                        "verified SDK dimensions and opaque RGBA pixels from partial-access thumbnails without a Rust pixel copy");
                result.putString("lutinrs_thumbnail_cancellation",
                        "verified original Android pre-cancel exception, no pixel callback, and a successful signal cannot be reused");
                result.putString("lutinrs_visual_media_changes",
                        "verified Rust generation pages respect partial selection, equal-generation windows are empty, and mismatched continuations are rejected");
                result.putString("lutinrs_visual_media_indexed_size",
                        "verified Rust indexed size and dimensions match SDK item metadata without opening the media");
                result.putString("lutinrs_visual_media_visibility_not_modification",
                        "verified later delta reports modified A only while fresh visibility includes unchanged newly selected B");
                result.putString("lutinrs_visual_media_open_cancellation",
                        "verified media pre-open cancellation preserves Android exception and does not enter the byte callback");
            } else if ("photoOwnerBaseline".equals(documentGrantPhase)) {
                checkPhotoOwnerWithoutGrant(context);
                result.putString("lutinrs_photo_owner_baseline",
                        "verified two published synthetic rows are hidden from the ungranted receiver and cleaned by the owner");
                result.putString("lutinrs_primary_media_store_revision",
                        "verified Rust epoch and generation match the SDK and publication advances the catalogue without granting access");
            } else if ("systemPicker".equals(documentGrantPhase)) {
                DocumentPickerFixture.run(this);
                result.putString("lutinrs_system_tree_picker",
                        "verified actual DocumentsUI cancel and exact selected subtree read without persistence");
            } else if ("systemPickerReleased".equals(documentGrantPhase)) {
                DocumentPickerFixture.requireReleased(context);
                result.putString("lutinrs_system_tree_picker_released",
                        "verified no picker fixture access in the fresh process");
            } else if ("treeList".equals(documentGrantPhase)) {
                DocumentGrantClientFixture.requireNoTreeGrant(context);
                DocumentGrantClientFixture.reset();
                startActivitySync(new android.content.Intent(context, DocumentGrantClientFixture.class)
                        .putExtra("treeGrantFixture", true).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK));
                int status = DocumentGrantClientFixture.awaitFinished();
                if (status != 0) throw new IllegalStateException("tree result did not list exact synthetic metadata: " + status);
                result.putString("lutinrs_document_tree_real_grant",
                        "verified delivered read-only cross-UID tree grant permits exact children but not a sibling root");
                result.putString("lutinrs_document_tree_file_slice",
                        "verified a listed file keeps tree identity and returns only the bounded positioned byte window");
                result.putString("lutinrs_document_tree_file_open_cancel",
                        "verified a real granted file opens once or preserves Android pre-open cancellation without reading");
            } else if ("treeReleased".equals(documentGrantPhase)) {
                DocumentGrantClientFixture.requireNoTreeGrant(context);
                result.putString("lutinrs_document_tree_released",
                        "verified no tree grant remains after stopping the disposable receiver");
            } else if ("imageMetadata".equals(documentGrantPhase)) {
                DocumentGrantClientFixture.requireNoImageGrant(context);
                DocumentGrantClientFixture.reset();
                startActivitySync(new android.content.Intent(context, DocumentGrantClientFixture.class)
                        .putExtra("imageMetadataFixture", true)
                        .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK));
                int status = DocumentGrantClientFixture.awaitFinished();
                if (status != 0) throw new IllegalStateException("image metadata grant result: " + status);
                result.putString("lutinrs_incoming_image_result", "verified a real cross-UID image SEND result with read-only grant and no payload access");
            } else if ("imageReleased".equals(documentGrantPhase)) {
                DocumentGrantClientFixture.requireNoImageGrant(context);
                result.putString("lutinrs_incoming_image_result_released", "verified temporary image URI access is absent after stopping the disposable receiver");
            } else if ("imageWithoutGrant".equals(documentGrantPhase)) {
                DocumentGrantClientFixture.requireNoImageFileGrant(context);
                DocumentGrantClientFixture.reset();
                startActivitySync(new android.content.Intent(context, DocumentGrantClientFixture.class)
                        .putExtra("imageWithoutGrantFixture", true)
                        .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK));
                int status = DocumentGrantClientFixture.awaitFinished();
                if (status != 0) throw new IllegalStateException("image denial after metadata delivery: " + status);
                result.putString("lutinrs_incoming_image_worker_grant_denied", "verified delivered image metadata grants no read access and denied open leaves no staged file");
            } else if ("imageHeader".equals(documentGrantPhase)) {
                DocumentGrantClientFixture.requireNoImageHeaderGrant(context);
                DocumentGrantClientFixture.reset();
                startActivitySync(new android.content.Intent(context, DocumentGrantClientFixture.class)
                        .putExtra("imageHeaderFixture", true)
                        .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK));
                int status = DocumentGrantClientFixture.awaitFinished();
                if (status != 0) throw new IllegalStateException("staged image codec header: " + status);
                result.putString("lutinrs_incoming_image_worker_header", "verified native PNG dimensions and pixel bound on an unpublished cross-UID image stage");
            } else if ("imageImport".equals(documentGrantPhase)) {
                DocumentGrantClientFixture.requireNoImageFileGrant(context);
                DocumentGrantClientFixture.reset();
                startActivitySync(new android.content.Intent(context, DocumentGrantClientFixture.class)
                        .putExtra("imageImportFixture", true)
                        .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK));
                int status = DocumentGrantClientFixture.awaitFinished();
                if (status != 0) throw new IllegalStateException("bounded image worker import: " + status);
                result.putString("lutinrs_incoming_image_worker_stage", "verified worker-only temporary shared image staging with byte limit and explicit publication");
                result.putString("lutinrs_incoming_image_worker_conflict", "verified destination created after image staging keeps its original inode and bytes");
            } else if ("imagePipe".equals(documentGrantPhase)) {
                DocumentGrantClientFixture.requireNoImagePipeGrant(context);
                DocumentGrantClientFixture.reset();
                startActivitySync(new android.content.Intent(context, DocumentGrantClientFixture.class)
                        .putExtra("imagePipeFixture", true)
                        .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK));
                int status = DocumentGrantClientFixture.awaitFinished();
                if (status != 0) throw new IllegalStateException("reliable image worker pipe: " + status);
                result.putString("lutinrs_incoming_image_worker_pipe", "verified reliable temporary shared image pipe under worker readiness and byte budgets");
            } else if ("imageIdlePipe".equals(documentGrantPhase)) {
                DocumentGrantClientFixture.requireNoIdleImagePipeGrant(context);
                DocumentGrantClientFixture.reset();
                startActivitySync(new android.content.Intent(context, DocumentGrantClientFixture.class)
                        .putExtra("imageIdlePipeFixture", true)
                        .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK));
                int status = DocumentGrantClientFixture.awaitFinished();
                if (status != 0) throw new IllegalStateException("idle image worker pipe: " + status);
                result.putString("lutinrs_incoming_image_worker_pipe_timeout", "verified zero-budget idle image pipe returns without publishing or retaining a private stage");
            } else if ("imageCancelPipe".equals(documentGrantPhase)) {
                DocumentGrantClientFixture.requireNoIdleImagePipeGrant(context);
                DocumentGrantClientFixture.reset();
                startActivitySync(new android.content.Intent(context, DocumentGrantClientFixture.class)
                        .putExtra("imageCancelPipeFixture", true)
                        .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK));
                int status = DocumentGrantClientFixture.awaitFinished();
                if (status != 0) throw new IllegalStateException("cancelled image worker pipe: " + status);
                result.putString("lutinrs_incoming_image_worker_pipe_cancelled", "verified image FIFO cancellation after resolver open leaves no stage or published file");
            } else if ("imageErrorPipe".equals(documentGrantPhase)) {
                DocumentGrantClientFixture.requireNoImageErrorPipeGrant(context);
                DocumentGrantClientFixture.reset();
                startActivitySync(new android.content.Intent(context, DocumentGrantClientFixture.class)
                        .putExtra("imageErrorPipeFixture", true)
                        .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK));
                int status = DocumentGrantClientFixture.awaitFinished();
                if (status != 0) throw new IllegalStateException("provider-rejected image pipe: " + status);
                result.putString("lutinrs_incoming_image_worker_provider_error", "verified provider pipe error after partial bytes leaves no stage or publication");
            } else if ("take".equals(documentGrantPhase)) {
                requireNoDocumentAccess(context);
                DocumentGrantClientFixture.reset();
                startActivitySync(new android.content.Intent(context, DocumentGrantClientFixture.class)
                        .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK));
                int status = DocumentGrantClientFixture.awaitFinished();
                if (status != 0) throw new IllegalStateException("persisted READ take: " + status);
                result.putString("lutinrs_document_actual_take", "one delivered cross-app READ grant persisted");
            } else if ("recover".equals(documentGrantPhase)) {
                int status = DocumentGrantClientFixture.readAndReleaseDocument(context);
                if (status != 0) throw new IllegalStateException("persisted READ recover/release: " + status);
                requireNoDocumentAccess(context);
                result.putString("lutinrs_document_actual_recover",
                        "persisted READ reopened synthetic bytes in new process, released, and denied");
            } else {
                throw new IllegalArgumentException("unexpected document grant phase");
            }
            result.putInt("lutinrs_document_pid", android.os.Process.myPid());
            code = Activity.RESULT_OK;
        } catch (Throwable failure) {
            result.putString("error", failure.toString());
        }
        finish(code, result);
    }

    private static final class VisualPermissionAbiContext extends android.content.ContextWrapper {
        static final String[] NAMES = {"android.permission.READ_MEDIA_IMAGES",
                "android.permission.READ_MEDIA_VIDEO", "android.permission.READ_MEDIA_VISUAL_USER_SELECTED"};
        static final int[] VALUES = {0, -1, 7};
        final RuntimeException sentinel = new IllegalStateException("synthetic second permission check");
        final int failAt;
        int calls;

        VisualPermissionAbiContext(Context base, int failAt) {
            super(base);
            this.failAt = failAt;
        }

        @Override public int checkSelfPermission(String name) {
            int index = calls++;
            if (index >= NAMES.length || !NAMES[index].equals(name)) {
                throw new IllegalArgumentException("unexpected synthetic permission query " + index);
            }
            if (calls == failAt) throw sentinel;
            return VALUES[index];
        }
    }

    private static native int verifyVisualPermissionAbi(Context context, int mode);
    private static native int visualPermissionAbiExceptionalReturn();

    private static void checkVisualPermissionAbi(Context context) {
        VisualPermissionAbiContext ordered = new VisualPermissionAbiContext(context, 0);
        if (verifyVisualPermissionAbi(ordered, 0) != 0 || ordered.calls != 3) {
            throw new IllegalStateException("Rust visual permissions did not preserve discriminating values");
        }
        VisualPermissionAbiContext failing = new VisualPermissionAbiContext(context, 2);
        try {
            verifyVisualPermissionAbi(failing, 1);
            throw new IllegalStateException("Rust returned success instead of the pending Java exception");
        } catch (RuntimeException failure) {
            if (failure != failing.sentinel) throw failure;
        }
        if (failing.calls != 2 || visualPermissionAbiExceptionalReturn() != 1)
            throw new IllegalStateException("Rust performed a third call or returned a partial ABI result");
        // Invalid name must be rejected before Java; the valid single call uses the same helper.
        VisualPermissionAbiContext single = new VisualPermissionAbiContext(context, 0);
        if (verifyVisualPermissionAbi(single, 2) != 0 || single.calls != 1)
            throw new IllegalStateException("single-permission delegation regressed");
    }

    private static final class QuietFocusFixtureListener implements AudioManager.OnAudioFocusChangeListener {
        @Override public void onAudioFocusChange(int ignored) { }
    }

    private static void awaitNativeFocusPhase(int phase) throws InterruptedException {
        long until = android.os.SystemClock.elapsedRealtime() + 4_000;
        int observed;
        do {
            observed = liveAudioFocusPhase();
            if (observed == phase) return;
            if (observed == 255 || observed > phase) break;
            Thread.sleep(20);
        } while (android.os.SystemClock.elapsedRealtime() < until);
        throw new IllegalStateException("audio focus phase " + phase + ", observed " + observed);
    }

    private void runLiveAudioFocusFixture() {
        Bundle result = new Bundle();
        int code = Activity.RESULT_CANCELED;
        AudioFocusFixtureActivity visible = null;
        android.os.HandlerThread handlerThread = null;
        AudioManager manager = null;
        android.media.AudioFocusRequest requestA = null;
        android.media.AudioFocusRequest requestB = null;
        android.media.AudioFocusRequest requestC = null;
        boolean heldA = false, heldB = false, heldC = false;
        try {
            System.loadLibrary("lutinrs_runnable_demo");
            AudioManager.OnAudioFocusChangeListener listener = newLiveAudioFocusFixture(getClass().getClassLoader());
            if (listener == null) throw new IllegalStateException("live-focus fixture must use an emulator");
            Context context = getTargetContext();
            visible = (AudioFocusFixtureActivity) startActivitySync(
                    new android.content.Intent(context, AudioFocusFixtureActivity.class)
                            .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK));
            if (!visible.awaitWindowFocus())
                throw new IllegalStateException("fixture Activity did not become the top window");

            final AudioFocusFixtureActivity foreground = visible;
            final boolean[] displayModes = {false};
            final boolean[] windowMetrics = {false};
            final boolean[] stableLayout = {false};
            final boolean[] screenFlag = {false};
            final int[] clipboardMetadata = {-1};
            final boolean[] attachmentChooser = {false};
            final RuntimeException[] clipboardFailure = {null};
            final int[] rustFocus = {-1};
            final int[] preferenceListener = {-1};
            final boolean[] directoryPicker = {false};
            runOnMainSync(new Runnable() {
                @Override public void run() {
                    checkViewHaptics(foreground);
                    preferenceListener[0] = verifyPrivatePreferenceListener(foreground);
                    directoryPicker[0] = checkDocumentTreeFixture(foreground);
                    displayModes[0] = compareOwnDisplayModes(foreground);
                    windowMetrics[0] = compareWindowMetrics(foreground);
                    stableLayout[0] = compareStableWindowLayout(foreground);
                    screenFlag[0] = verifyKeepScreenOn(foreground);
                    if (disposableClipboardFixture) {
                        try {
                            clipboardMetadata[0] = verifyOwnSyntheticClipboardOffer(foreground);
                            attachmentChooser[0] = checkOwnAttachmentChooserShape(foreground);
                        } catch (RuntimeException error) {
                            clipboardFailure[0] = error;
                        }
                    }
                    rustFocus[0] = verifyRustFocusOnlyRequest(foreground, foreground.getClassLoader());
                }
            });
            if (disposableClipboardFixture) {
                if (clipboardFailure[0] != null) throw clipboardFailure[0];
                if (clipboardMetadata[0] != 0)
                    throw new IllegalStateException("clipboard description fixture step " + clipboardMetadata[0]);
                result.putString("lutinrs_clipboard_image_offer", "verified foreground synthetic clip MIME and copy time through metadata only on API 35");
                result.putString("lutinrs_clipboard_image_paste", "verified explicit image paste returns the same-clip synthetic URI without provider opens");
                result.putString("lutinrs_clipboard_plain_budget",
                        "verified exact UTF-16 paste budget and empty or URI-only behavior without a provider open");
                result.putString("lutinrs_clipboard_styled_budget",
                        "verified plain clipboard budget on Android's styled CharSequence as well as String");
                result.putString("lutinrs_clipboard_sensitive_hint",
                        "verified opt-in sensitive clipboard metadata without changing the text or ordinary copy defaults");
                int providerStatus = checkPrivateShareProvider(foreground);
                if (providerStatus != 0)
                    throw new IllegalStateException("private share provider fixture failed: " + providerStatus);
                result.putString("lutinrs_private_share_provider", "verified own path-only and no-grant manifest metadata without opening a provider");
                int opens = ClipboardUriFixtureProvider.OPENS.get();
                int pathStatus = checkPrivateSharePath(foreground);
                if (pathStatus != 0 || ClipboardUriFixtureProvider.OPENS.get() != opens)
                    throw new IllegalStateException("private share path fixture failed: " + pathStatus);
                result.putString("lutinrs_private_share_path", "verified one exact decoded Android grant path and rejected its neighbor without provider opens");
                if (!attachmentChooser[0]) throw new IllegalStateException("own attachment chooser fixture failed");
                result.putString("lutinrs_private_attachment_chooser", "verified same URI and only read flags on Android chooser and payload without dispatch");
            }
            if (!directoryPicker[0]) throw new IllegalStateException("native directory picker or tree token fixture failed");
            result.putString("lutinrs_document_tree_selection",
                    "verified fixed system tree-picker request and bounded synthetic root/grant classification");
            if (preferenceListener[0] != 0)
                throw new IllegalStateException("private SharedPreferences fixture " + preferenceListener[0]);
            checkBoundedPreferenceString(foreground);
            result.putString("lutinrs_preference_utf16_buffer",
                    "verified exact bounded UTF-16 preference reads and original wrong-type exception");
            checkWorkerPreferenceListener(foreground);
            result.putString("lutinrs_worker_preference_listener",
                    "verified worker commit main delivery and rejection of a callback queued before close");
            result.putString("lutinrs_private_preference_listener",
                    "verified exact private file UTF-16 keys clear signal and explicit unregister");
            if (rustFocus[0] != 0) throw new IllegalStateException("Rust focus-only request " + rustFocus[0]);
            checkGalleryPublication(foreground);
            result.putString("lutinrs_gallery_album",
                    "verified default Pictures and a single Unicode child album through MediaStore");
            result.putString("lutinrs_gallery_receipt_share",
                    "verified the same published URI and read-only MIME payload on two intercepted chooser offers");
            result.putString("lutinrs_gallery_file_range",
                    "verified bounded app file range publication without changing source cursor");
            checkGalleryRollback(foreground.getApplicationContext());
            result.putString("lutinrs_gallery_rollback",
                    "verified one-row rollback and original errors for open write and commit failures");
            result.putString("lutinrs_gallery_publication",
                    "verified new owned MediaStore image byte identity and cleared pending status");
            if (!displayModes[0]) throw new IllegalStateException("Rust display mode catalog differs from SDK");
            if (!windowMetrics[0]) throw new IllegalStateException("Rust window bounds differ from SDK");
            if (!stableLayout[0]) throw new IllegalStateException("Rust stable window layout differs from SDK");
            if (!screenFlag[0]) throw new IllegalStateException("Rust own screen-retention flag changed unrelated flags");
            result.putString("lutinrs_keep_screen_window", "verified only the own window screen-retention bit changed and was restored");
            checkVisualPermissionAbi(foreground);
            result.putString("lutinrs_visual_media_permission_abi",
                    "verified synthetic permission field order, raw values and exception identity at the second JNI call");
            int floatRegion = verifyFloatArrayRegion(new float[] {59.94f, -0.0f, 144.0f}, new float[0]);
            if (floatRegion != 0) throw new IllegalStateException("Rust float array copy " + floatRegion);
            result.putString("lutinrs_jni_float_array",
                    "verified exact nonempty float values, signed zero, short refusal and empty array on ART");
            long[] longRegion = {11L, 0x200000001L, -0x300000002L, 33L};
            byte[] wrongLong = {4, 6};
            int longStatus = verifyLongArrayRegion(longRegion, wrongLong);
            if (longStatus != 0
                    || !java.util.Arrays.equals(longRegion, new long[] {11L, Long.MIN_VALUE + 7, 0x100000003L, 33L})
                    || !java.util.Arrays.equals(wrongLong, new byte[] {4, 6})) {
                throw new IllegalStateException("Rust long array region " + longStatus);
            }
            result.putString("lutinrs_jni_long_region", "verified direct signed 64-bit array region reads and writes with untouched neighbors on ART");
            int[] intRegion = {11, 0x60000001, -0x50000002, 33};
            long[] wrongInt = {4L, 6L};
            int intStatus = verifyIntArrayRegion(intRegion, wrongInt);
            if (intStatus != 0
                    || !java.util.Arrays.equals(intRegion, new int[] {11, Integer.MIN_VALUE + 9, 0x70000007, 33})
                    || !java.util.Arrays.equals(wrongInt, new long[] {4L, 6L})) {
                throw new IllegalStateException("Rust int array region " + intStatus);
            }
            result.putString("lutinrs_jni_int_region", "verified direct signed 32-bit array region reads and writes with untouched neighbors on ART");
            short[] shortRegion = {11, 0x6001, -0x5002, 33};
            int[] wrongShort = {4, 6};
            int shortStatus = verifyShortArrayRegion(shortRegion, wrongShort);
            if (shortStatus != 0
                    || !java.util.Arrays.equals(shortRegion, new short[] {11, Short.MIN_VALUE + 9, 0x7007, 33})
                    || !java.util.Arrays.equals(wrongShort, new int[] {4, 6})) {
                throw new IllegalStateException("Rust short array region " + shortStatus);
            }
            result.putString("lutinrs_jni_short_region", "verified direct signed 16-bit array region reads and writes with untouched neighbors on ART");
            float[] floatBits = {11, -0.0f, Float.intBitsToFloat(0x7fc01234), 33};
            int[] notFloat = {4, 6};
            if (verifyFloatBitsRegion(floatBits, notFloat) != 0 || floatBits[0] != 11 || floatBits[3] != 33
                    || Float.floatToRawIntBits(floatBits[1]) != 1
                    || Float.floatToRawIntBits(floatBits[2]) != 0x7fc05678
                    || !java.util.Arrays.equals(notFloat, new int[] {4, 6})) {
                throw new IllegalStateException("JNI exact float region changed bits or surrounding values");
            }
            double[] doubleBits = {11, -0.0, Double.longBitsToDouble(0x7ff8000000001234L), 33};
            int[] notDouble = {4, 6};
            if (verifyDoubleBitsRegion(doubleBits, notDouble) != 0 || doubleBits[0] != 11 || doubleBits[3] != 33
                    || Double.doubleToRawLongBits(doubleBits[1]) != 1
                    || Double.doubleToRawLongBits(doubleBits[2]) != 0x7ff8000000005678L
                    || !java.util.Arrays.equals(notDouble, new int[] {4, 6})) {
                throw new IllegalStateException("JNI exact double region changed bits or surrounding values");
            }
            result.putString("lutinrs_jni_float_double_regions", "verified bounded float and double array regions preserve signed zero and exact payload bits on ART");
            char[] charRegion = {11, 0xd83d, 0xde80, 33};
            short[] wrongChar = {4, 6};
            int charStatus = verifyCharArrayRegion(charRegion, wrongChar);
            if (charStatus != 0
                    || !java.util.Arrays.equals(charRegion, new char[] {11, 0xd800, 0, 33})
                    || !java.util.Arrays.equals(wrongChar, new short[] {4, 6})) {
                throw new IllegalStateException("Rust char array region " + charStatus);
            }
            result.putString("lutinrs_jni_char_region", "verified bounded Java char array regions preserve surrogate and zero code units on ART");
            boolean[] boolRegion = {true, false, true, false};
            int[] wrongBool = {4, 6};
            int boolStatus = verifyBooleanArrayRegion(boolRegion, wrongBool);
            if (boolStatus != 0
                    || !java.util.Arrays.equals(boolRegion, new boolean[] {true, true, false, false})
                    || !java.util.Arrays.equals(wrongBool, new int[] {4, 6})) {
                throw new IllegalStateException("Rust boolean array region " + boolStatus);
            }
            result.putString("lutinrs_jni_boolean_region", "verified bounded Java boolean array regions reject noncanonical JNI bytes before writing on ART");
            int[] localInts = {31, -8, 17, 62};
            byte[] wrongLocal = {4, 6};
            int localStatus = verifyLocalIntArray(localInts, wrongLocal);
            if (localStatus != 0
                    || !java.util.Arrays.equals(localInts, new int[] {31, Integer.MIN_VALUE + 5, 0x70000009, 62})
                    || !java.util.Arrays.equals(wrongLocal, new byte[] {4, 6})) {
                throw new IllegalStateException("Rust repeated local int array " + localStatus);
            }
            result.putString("lutinrs_jni_local_int_array", "verified one validated local int array supports repeated bounded reads and writes on ART");
            if (!verifyIncomingImageShareContract()) throw new IllegalStateException("incoming image share contract failed");
            result.putString("lutinrs_incoming_image_share", "verified bounded typed single image SEND metadata without dispatch or provider access");
            if (!verifyIncomingImageSharesContract()) throw new IllegalStateException("incoming image share list failed");
            result.putString("lutinrs_incoming_image_shares", "verified bounded typed image SEND_MULTIPLE preserves sender order and rejects invalid lists");
            if (!verifyIncomingImageClipContract()) throw new IllegalStateException("incoming image ClipData contract failed");
            result.putString("lutinrs_incoming_image_clip", "verified opt-in incoming ClipData URI order and strict explicit stream precedence");
            if (!verifyParceledImageShareMetadata()) throw new IllegalStateException("parceled image share failed");
            result.putString("lutinrs_incoming_image_parcel", "verified typed single and ordered multi image metadata from Android-parceled Intents");
            if (!verifyBoundedIntentCaption()) throw new IllegalStateException("bounded Intent caption failed");
            result.putString("lutinrs_intent_bounded_caption", "verified explicit String extras respect exact UTF-16 budget without coercing other types");
            result.putString("lutinrs_own_stable_window_layout", "verified stable system-bar and cutout insets from the current bounds snapshot against Android SDK");
            result.putString("lutinrs_own_window_bounds", "verified current and maximum app window bounds independently against the Android SDK");
            result.putString("lutinrs_view_haptic_feedback",
                    "verified semantic haptic arguments and Android detached-View refusal without vibrating");
            result.putString("lutinrs_own_display_modes",
                    "verified app display mode order, geometry and refresh against Android SDK");
            result.putString("lutinrs_native_output_generation",
                    "verified old unstarted PCM input and notices retire without affecting a fresh AAudio stream");
            result.putString("lutinrs_native_output_content_type",
                    "verified unstarted media speech readback and refusal to change voice preset to music");
            result.putString("lutinrs_native_output_spatialization",
                    "verified unstarted stream-specific never policy and untouched default");
            result.putString("lutinrs_native_output_sample_rate",
                    "verified platform-chosen positive rate and exact reopen before playback");
            result.putString("lutinrs_native_output_performance",
                    "verified native none preference and negotiated none for an unstarted output");
            int streamUsage = verifyNativeStreamUsage();
            if (streamUsage != 0) throw new IllegalStateException("Rust AAudio usage " + streamUsage);
            result.putString("lutinrs_native_output_usage", "verified unstarted AAudio reports media voice communication then media on separate app streams");
            result.putString("lutinrs_native_reported_content", "verified native explicit movie implicit voice speech and explicit music without starting playback");
            result.putString("lutinrs_native_focus_only_request",
                    "verified Rust app focus-only prepare request and abandon on the foreground emulator Activity");
            result.putString("lutinrs_native_focus_pcm_gate",
                    "verified focus-owned AAudio gate stays pending before start and is retired on abandon");

            manager = visible.getSystemService(AudioManager.class);
            if (manager == null) throw new IllegalStateException("missing AudioManager");
            handlerThread = new android.os.HandlerThread("lutinrs-live-focus-fixture");
            handlerThread.start();
            android.os.Handler handler = new android.os.Handler(handlerThread.getLooper());
            android.media.AudioAttributes attributes = new android.media.AudioAttributes.Builder()
                    .setUsage(android.media.AudioAttributes.USAGE_MEDIA)
                    .setContentType(android.media.AudioAttributes.CONTENT_TYPE_SPEECH).build();
            requestA = new android.media.AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                    .setAudioAttributes(attributes).setOnAudioFocusChangeListener(listener, handler).build();
            requestB = new android.media.AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT)
                    .setAudioAttributes(attributes)
                    .setOnAudioFocusChangeListener(new QuietFocusFixtureListener(), handler).build();

            requestC = new android.media.AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                    .setAudioAttributes(attributes)
                    .setOnAudioFocusChangeListener(new QuietFocusFixtureListener(), handler).build();

            int grantedA = manager.requestAudioFocus(requestA);
            heldA = grantedA != AudioManager.AUDIOFOCUS_REQUEST_FAILED;
            if (grantedA != AudioManager.AUDIOFOCUS_REQUEST_GRANTED)
                throw new IllegalStateException("foreground request A not granted: " + grantedA);
            armLiveAudioFocusFixture(handlerThread.getThreadId());
            int grantedB = manager.requestAudioFocus(requestB);
            heldB = grantedB != AudioManager.AUDIOFOCUS_REQUEST_FAILED;
            if (grantedB != AudioManager.AUDIOFOCUS_REQUEST_GRANTED)
                throw new IllegalStateException("transient request B not granted: " + grantedB);

            awaitNativeFocusPhase(1);
            if (manager.abandonAudioFocusRequest(requestB) != AudioManager.AUDIOFOCUS_REQUEST_GRANTED)
                throw new IllegalStateException("could not abandon fixture request B");
            heldB = false;
            awaitNativeFocusPhase(2);
            int grantedC = manager.requestAudioFocus(requestC);
            heldC = grantedC != AudioManager.AUDIOFOCUS_REQUEST_FAILED;
            if (grantedC != AudioManager.AUDIOFOCUS_REQUEST_GRANTED)
                throw new IllegalStateException("permanent request C not granted: " + grantedC);
            awaitNativeFocusPhase(3);
            if (manager.abandonAudioFocusRequest(requestC) != AudioManager.AUDIOFOCUS_REQUEST_GRANTED)
                throw new IllegalStateException("could not abandon fixture request C");
            heldC = false;

            // Bound the negative observation. Any further callback to A,
            // including a spurious gain, is recorded as an invalid phase.
            long observeUntil = android.os.SystemClock.elapsedRealtime() + 350;
            do {
                if (liveAudioFocusPhase() != 3)
                    throw new IllegalStateException("permanently lost request received another callback");
                Thread.sleep(20);
            } while (android.os.SystemClock.elapsedRealtime() < observeUntil);
            if (liveAudioFocusPhase() != 3)
                throw new IllegalStateException("unexpected callback at the end of permanent-loss check");
            result.putString("lutinrs_live_audio_focus_permanent",
                    "verified native permanent loss and no regain in a bounded check after replacement release");
            if (manager.abandonAudioFocusRequest(requestA) != AudioManager.AUDIOFOCUS_REQUEST_GRANTED)
                throw new IllegalStateException("could not abandon fixture request A");
            heldA = false;
            result.putString("lutinrs_live_audio_focus",
                    "verified Android loss and regain on the intended native listener Handler without playback");
            code = Activity.RESULT_OK;
        } catch (Throwable failure) {
            result.putString("error", failure.toString());
        } finally {
            armLiveAudioFocusFixture(0);
            try {
                try {
                    if (heldC && manager != null) manager.abandonAudioFocusRequest(requestC);
                } finally {
                    if (heldB && manager != null) manager.abandonAudioFocusRequest(requestB);
                }
            } finally {
                try {
                    if (heldA && manager != null) manager.abandonAudioFocusRequest(requestA);
                } finally {
                    if (handlerThread != null) {
                        handlerThread.quitSafely();
                        try { handlerThread.join(2000); } catch (InterruptedException ignored) {
                            Thread.currentThread().interrupt();
                        }
                    }
                    if (visible != null) {
                        final AudioFocusFixtureActivity window = visible;
                        runOnMainSync(new Runnable() {
                            @Override public void run() { window.finish(); }
                        });
                    }
                }
            }
        }
        finish(code, result);
    }

    private void waitForCommittedBack(int expected) throws InterruptedException {
        long deadline = android.os.SystemClock.elapsedRealtime() + 2500;
        while (ownBackDeliveries() < expected && android.os.SystemClock.elapsedRealtime() < deadline) {
            Thread.sleep(15);
        }
        waitForIdleSync();
        if (ownBackDeliveries() != expected) {
            throw new IllegalStateException("Back count " + ownBackDeliveries() + ", expected " + expected);
        }
    }

    private static int activityWindowBits(Activity window) {
        return (window.hasWindowFocus() ? 1 : 0)
            | (window.isFinishing() ? 2 : 0)
            | (window.isDestroyed() ? 4 : 0)
            | (window.isInMultiWindowMode() ? 8 : 0)
            | (window.isInPictureInPictureMode() ? 16 : 0);
    }

    private void runBackFixture() {
        Bundle result = new Bundle();
        int code = Activity.RESULT_CANCELED;
        AudioFocusFixtureActivity current = null;
        try {
            System.loadLibrary("lutinrs_runnable_demo");
            int count = ownBackDeliveries();
            final ClassLoader appLoader = getTargetContext().getClassLoader();
            for (int generation = 0; generation < 2; generation++) {
                current = (AudioFocusFixtureActivity) startActivitySync(
                        new android.content.Intent(getTargetContext(), AudioFocusFixtureActivity.class)
                                .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK));
                if (!current.awaitWindowFocus())
                    throw new IllegalStateException("Back fixture not foreground: generation " + generation);
                final AudioFocusFixtureActivity window = current;
                final int[] status = {-1};
                runOnMainSync(new Runnable() {
                    @Override public void run() {
                        if (!window.hasWindowFocus() || window.isDestroyed() || window.isFinishing()) {
                            status[0] = -2;
                        } else if (verifyActivityWindowSnapshot(window, activityWindowBits(window)) != 0
                                   || verifyActivityWindowSnapshot(new Object(), -1) != 0) {
                            status[0] = -4;
                        } else {
                            status[0] = installOwnBack(window, appLoader);
                        }
                    }
                });
                if (status[0] != 0) throw new IllegalStateException("Back install " + status[0]);

                // Exercise Android's ordinary Back input path; do not call
                // OnBackInvokedCallback.onBackInvoked directly.
                sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
                waitForCommittedBack(++count);
                final boolean useDrop = generation == 1;
                runOnMainSync(new Runnable() {
                    @Override public void run() {
                        if (window.isFinishing() || window.isDestroyed()) {
                            status[0] = -2;
                        } else if (!useDrop) {
                            status[0] = uninstallOwnBack();
                        } else {
                            RuntimeException expected = new IllegalStateException("Back drop fixture sentinel");
                            window.backDropFixtureError = expected;
                            try {
                                int unexpected = dropOwnBackWithPending(window);
                                status[0] = -10 - unexpected;
                            } catch (RuntimeException returned) {
                                status[0] = returned == expected ? 0 : -3;
                            } finally {
                                window.backDropFixtureError = null;
                            }
                        }
                    }
                });
                if (status[0] != 0) throw new IllegalStateException("Back uninstall " + status[0]);
                if (!useDrop) {
                    runOnMainSync(new Runnable() {
                        @Override public void run() {
                            status[0] = prepareDormantBack(window, appLoader);
                        }
                    });
                    if (status[0] != 0) throw new IllegalStateException("Back dormant prepare " + status[0]);
                }

                // Root Activity Back may finish or background the task,
                // depending on launcher configuration and Android version.
                sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
                long deadline = android.os.SystemClock.elapsedRealtime() + 2500;
                final boolean[] left = {false};
                while (!left[0] && android.os.SystemClock.elapsedRealtime() < deadline) {
                    runOnMainSync(new Runnable() {
                        @Override public void run() {
                            left[0] = window.isFinishing() || window.isDestroyed() || !window.hasWindowFocus();
                        }
                    });
                    if (!left[0]) Thread.sleep(15);
                }
                if (!left[0] || ownBackDeliveries() != count)
                    throw new IllegalStateException("normal Back did not resume after unregister");
                runOnMainSync(new Runnable() {
                    @Override public void run() {
                        if (!window.isDestroyed() && !window.isFinishing()) window.finish();
                    }
                });
                if (!window.awaitDestroyed())
                    throw new IllegalStateException("Back fixture destroy not delivered: generation " + generation);
                waitForIdleSync();
                if (!useDrop) {
                    runOnMainSync(new Runnable() {
                        @Override public void run() {
                            status[0] = verifyActivityWindowSnapshot(window, activityWindowBits(window)) == 0
                                ? activateRetiredBack() : -5;
                        }
                    });
                    if (status[0] != 0) throw new IllegalStateException("Back allowed retired window: " + status[0]);
                }
                current = null;
            }
            if (ownBackClassBindings() != 1)
                throw new IllegalStateException("Back DEX binding count " + ownBackClassBindings());
            current = (AudioFocusFixtureActivity) startActivitySync(
                    new android.content.Intent(getTargetContext(), AudioFocusFixtureActivity.class)
                            .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK));
            if (!current.awaitWindowFocus()) throw new IllegalStateException("predictive Back window not focused");
            final AudioFocusFixtureActivity predictiveWindow = current;
            final int[] predictiveStatus = {-1};
            runOnMainSync(new Runnable() {
                @Override public void run() {
                    Object generated = makeSyntheticPredictiveBack(appLoader);
                    if (!(generated instanceof android.window.OnBackAnimationCallback)) {
                        predictiveStatus[0] = -2;
                        return;
                    }
                    android.window.OnBackAnimationCallback callback = (android.window.OnBackAnimationCallback) generated;
                    callback.onBackStarted(new android.window.BackEvent(-3.5f, 87f, 0f, 0));
                    callback.onBackProgressed(new android.window.BackEvent(44.25f, 10f, .625f, 1));
                    callback.onBackProgressed(new android.window.BackEvent(Float.NaN, Float.NaN, 1f, 0));
                    callback.onBackProgressed(new android.window.BackEvent(8f, 8f, 1.5f, 1));
                    callback.onBackCancelled();
                    callback.onBackInvoked(); // unregistered synthetic receiver must not enter the real gate
                    if (predictiveBackPhases() != 63) {
                        predictiveStatus[0] = -100 - predictiveBackPhases();
                        return;
                    }
                    predictiveStatus[0] = installPredictiveBack(predictiveWindow, appLoader);
                }
            });
            if (predictiveStatus[0] != 0 || ownBackDeliveries() != count)
                throw new IllegalStateException("predictive Back synthetic payload or install " + predictiveStatus[0]);
            sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
            waitForCommittedBack(++count);
            runOnMainSync(new Runnable() {
                @Override public void run() {
                    predictiveStatus[0] = uninstallOwnBack();
                    predictiveWindow.finish();
                }
            });
            if (predictiveStatus[0] != 0 || !predictiveWindow.awaitDestroyed())
                throw new IllegalStateException("predictive Back did not retire cleanly");
            current = null;
            result.putString("lutinrs_predictive_app_back",
                    "verified cached predictive Back reads across callback frames and actual registered Back commit");
            result.putString("lutinrs_back_cached_class", "verified one Back DEX binding across two Activities and a dormant registration");
            result.putString("lutinrs_committed_app_back",
                    "verified default Back after explicit unregister and Drop preserving the original Java throwable");
            result.putString("lutinrs_back_weak_window", "verified dormant Back registration refuses activation after Activity destruction");
            result.putString("lutinrs_activity_window_reader", "verified frame-local Activity window reader reuses bindings before and after destruction");
            result.putString("lutinrs_activity_window_snapshot", "verified exact Activity window state before and after destruction without mode changes");
            code = Activity.RESULT_OK;
        } catch (Throwable failure) {
            result.putString("error", failure.toString());
        } finally {
            final AudioFocusFixtureActivity cleanup = current;
            runOnMainSync(new Runnable() {
                @Override public void run() {
                    uninstallOwnBack();
                    if (cleanup != null) cleanup.finish();
                }
            });
        }
        finish(code, result);
    }

    private static void injectBackTouch(android.app.UiAutomation automation, long start, int action, float x, float y) {
        android.view.MotionEvent event = android.view.MotionEvent.obtain(
                start, android.os.SystemClock.uptimeMillis(), action, x, y, 0);
        try {
            event.setSource(android.view.InputDevice.SOURCE_TOUCHSCREEN);
            if (!automation.injectInputEvent(event, true)) throw new IllegalStateException("fixture gesture injection rejected");
        } finally {
            event.recycle();
        }
    }

    private static void awaitPredictiveGesture(int phase, int atLeast) {
        long deadline = android.os.SystemClock.uptimeMillis() + 3000;
        while (android.os.SystemClock.uptimeMillis() < deadline) {
            if (predictiveGestureObservation(phase) >= atLeast) return;
            android.os.SystemClock.sleep(20);
        }
        throw new IllegalStateException("system Back gesture stage " + phase + ", counts "
                + predictiveGestureObservation(1) + "/" + predictiveGestureObservation(2)
                + "/" + predictiveGestureObservation(3));
    }

    private void runPredictiveGestureFixture() {
        Bundle result = new Bundle();
        int code = Activity.RESULT_CANCELED;
        AudioFocusFixtureActivity visible = null;
        try {
            System.loadLibrary("lutinrs_runnable_demo");
            visible = (AudioFocusFixtureActivity) startActivitySync(
                    new android.content.Intent(getTargetContext(), AudioFocusFixtureActivity.class)
                            .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK));
            if (!visible.awaitWindowFocus()) throw new IllegalStateException("predictive gesture fixture not focused");
            final AudioFocusFixtureActivity window = visible;
            final int[] status = {-1};
            final android.graphics.Rect[] bounds = {null};
            runOnMainSync(new Runnable() {
                @Override public void run() {
                    ClassLoader loader = window.getClassLoader();
                    if (makeSyntheticPredictiveBack(loader) == null) return; // prepare reader only; no callbacks called
                    status[0] = installPredictiveBack(window, loader);
                    bounds[0] = window.getWindowManager().getCurrentWindowMetrics().getBounds();
                }
            });
            if (status[0] != 0 || bounds[0] == null) throw new IllegalStateException("predictive gesture fixture not installed");
            setPredictiveGestureFixture(true);
            android.app.UiAutomation automation = getUiAutomation();
            if (automation == null) throw new IllegalStateException("predictive gesture fixture lacks UiAutomation");
            float x = bounds[0].left + 2f, y = bounds[0].exactCenterY();
            float step = bounds[0].width() * .044f;
            int committed = ownBackDeliveries();
            long start = android.os.SystemClock.uptimeMillis();
            injectBackTouch(automation, start, android.view.MotionEvent.ACTION_DOWN, x, y);
            for (int i = 1; i <= 6; ++i) {
                android.os.SystemClock.sleep(18);
                injectBackTouch(automation, start, android.view.MotionEvent.ACTION_MOVE, x + step * i, y);
            }
            try {
                awaitPredictiveGesture(1, 1);
                awaitPredictiveGesture(2, 1);
            } finally {
                injectBackTouch(automation, start, android.view.MotionEvent.ACTION_CANCEL, x + step * 6, y);
            }
            awaitPredictiveGesture(3, 1);
            if (ownBackDeliveries() != committed)
                throw new IllegalStateException("canceled edge motion committed Back");

            int progress = predictiveGestureObservation(2);
            start = android.os.SystemClock.uptimeMillis();
            injectBackTouch(automation, start, android.view.MotionEvent.ACTION_DOWN, x, y);
            for (int i = 1; i <= 12; ++i) {
                android.os.SystemClock.sleep(18);
                injectBackTouch(automation, start, android.view.MotionEvent.ACTION_MOVE, x + step * i, y);
            }
            injectBackTouch(automation, start, android.view.MotionEvent.ACTION_UP, x + step * 12, y);
            awaitPredictiveGesture(1, 2);
            awaitPredictiveGesture(2, progress + 1);
            waitForCommittedBack(committed + 1);
            if (predictiveGestureObservation(3) != 1)
                throw new IllegalStateException("successful edge motion delivered cancellation");
            result.putString("lutinrs_predictive_system_gesture",
                    "verified system-dispatched edge gesture progress cancellation and commit in the disposable app");
            code = Activity.RESULT_OK;
        } catch (Throwable failure) {
            result.putString("error", failure.toString());
        } finally {
            setPredictiveGestureFixture(false);
            final AudioFocusFixtureActivity cleanup = visible;
            runOnMainSync(new Runnable() {
                @Override public void run() {
                    uninstallOwnBack();
                    if (cleanup != null) cleanup.finish();
                }
            });
        }
        finish(code, result);
    }

    @Override public void onStart() {
        if (predictiveGestureFixture) {
            runPredictiveGestureFixture();
            return;
        }
        if (gallerySharesheetFixture) {
            Bundle result = new Bundle();
            int code = Activity.RESULT_CANCELED;
            try {
                if (android.os.Build.VERSION.SDK_INT != 35)
                    throw new IllegalStateException("disposable chooser fixture requires API 35");
                System.loadLibrary("lutinrs_runnable_demo");
                GallerySharesheetFixture.run(this);
                result.putString("lutinrs_gallery_sharesheet_real",
                        "verified cancel preserves one saved GIF and a second UID reads exact bytes after chooser selection");
                code = Activity.RESULT_OK;
            } catch (Throwable failure) {
                result.putString("error", failure.toString());
            }
            finish(code, result);
            return;
        }
        if (fileAllocationFixture) {
            Bundle result = new Bundle();
            int code = Activity.RESULT_CANCELED;
            try {
                System.loadLibrary("lutinrs_runnable_demo");
                java.io.File fixture = java.io.File.createTempFile("lutinrs-accounting-", ".tmp", getTargetContext().getCacheDir());
                try {
                    try (java.io.RandomAccessFile data = new java.io.RandomAccessFile(fixture, "rw")) {
                        data.seek(1024L * 1024L);
                        data.write(new byte[] {1, 2, 3, 4});
                        data.getFD().sync();
                    }
                    try (android.os.ParcelFileDescriptor pfd = android.os.ParcelFileDescriptor.open(
                            fixture, android.os.ParcelFileDescriptor.MODE_READ_ONLY)) {
                        android.system.StructStat stat = android.system.Os.fstat(pfd.getFileDescriptor());
                        if (stat.st_size != 1024L * 1024L + 4) throw new IllegalStateException("fixture length");
                        int status = verifyAppFileAllocation(pfd.getFd(), stat.st_size, stat.st_blocks, stat.st_blksize);
                        if (status != 0) throw new IllegalStateException("native private file accounting " + status);
                    }
                } finally {
                    if (!fixture.delete()) throw new IOException("could not remove private accounting fixture");
                }
                result.putString("lutinrs_app_file_allocation", "verified sparse private file logical and allocated bytes match Android descriptor accounting");
                code = Activity.RESULT_OK;
            } catch (Throwable failure) {
                result.putString("error", failure.toString());
            }
            finish(code, result);
            return;
        }
        if (thermalCallbackFixture != 0) {
            Bundle result = new Bundle();
            int code = Activity.RESULT_CANCELED;
            try {
                if (android.os.Build.VERSION.SDK_INT != 35) throw new IllegalStateException("fixture requires API 35");
                System.loadLibrary("lutinrs_runnable_demo");
                int status = verifyThermalCallbackFixture(thermalCallbackFixture);
                if (status != 0) throw new IllegalStateException("native thermal callback fixture " + status);
                result.putString("lutinrs_thermal_callback", "verified ordered synthetic Android thermal status callbacks wake the app native Looper");
                code = Activity.RESULT_OK;
            } catch (Throwable failure) {
                result.putString("error", failure.toString());
            }
            finish(code, result);
            return;
        }
        if (notificationLedgerFixture != null) {
            runNotificationLedgerFixture();
            return;
        }
        if (backFixture) {
            runBackFixture();
            return;
        }
        if (liveAudioFocusFixture) {
            runLiveAudioFocusFixture();
            return;
        }
        if (ambientTemperatureFixture) {
            Bundle result = new Bundle();
            int code = Activity.RESULT_CANCELED;
            try {
                System.loadLibrary("lutinrs_runnable_demo");
                int status = verifyAmbientTemperatureFixture(getTargetContext());
                if (status != 0) throw new IllegalStateException("native temperature fixture " + status);
                result.putString("lutinrs_native_ambient_temperature", "verified ordered virtual ambient Celsius including a negative value through an app NDK Looper");
                code = Activity.RESULT_OK;
            } catch (Throwable failure) {
                result.putString("error", failure.toString());
            }
            finish(code, result);
            return;
        }
        if (humidityFixture) {
            Bundle result = new Bundle();
            int code = Activity.RESULT_CANCELED;
            try {
                System.loadLibrary("lutinrs_runnable_demo");
                int status = verifyHumidityFixture(getTargetContext());
                if (status != 0) throw new IllegalStateException("native humidity fixture " + status);
                result.putString("lutinrs_native_humidity", "verified ordered virtual relative humidity percent through an app NDK Looper");
                code = Activity.RESULT_OK;
            } catch (Throwable failure) {
                result.putString("error", failure.toString());
            }
            finish(code, result);
            return;
        }
        if (magneticFieldFixture) {
            Bundle result = new Bundle();
            int code = Activity.RESULT_CANCELED;
            try {
                System.loadLibrary("lutinrs_runnable_demo");
                Context context = getTargetContext();
                android.hardware.SensorManager manager = (android.hardware.SensorManager)
                        context.getSystemService(Context.SENSOR_SERVICE);
                android.hardware.Sensor reference = manager.getDefaultSensor(android.hardware.Sensor.TYPE_MAGNETIC_FIELD);
                if (reference == null) throw new IllegalStateException("virtual magnetometer absent");
                int status = verifyMagneticFieldFixture(context, reference.getResolution(),
                        reference.getReportingMode(), reference.isWakeUpSensor(), reference.getMinDelay());
                if (status != 0) throw new IllegalStateException("native magnetic fixture " + status);
                result.putString("lutinrs_native_magnetic_field",
                        "verified ordered injected magnetic microtesla vectors on an app NDK queue with explicit disable");
                code = Activity.RESULT_OK;
            } catch (Throwable failure) {
                result.putString("error", failure.toString());
            }
            finish(code, result);
            return;
        }
        if (pressureFixture) {
            Bundle result = new Bundle();
            int code = Activity.RESULT_CANCELED;
            try {
                System.loadLibrary("lutinrs_runnable_demo");
                int status = verifyPressureFixture(getTargetContext());
                if (status != 0) throw new IllegalStateException("native pressure fixture " + status);
                result.putString("lutinrs_native_pressure", "verified ordered virtual barometer hPa on an app NDK Looper with explicit disable");
                result.putString("lutinrs_native_pressure_timing", "verified native barometer rejects too-fast requests and reports rounded submitted timing");
                result.putString("lutinrs_native_pressure_retime", "verified active native barometer retiming keeps the same queue and ordered virtual samples");
                code = Activity.RESULT_OK;
            } catch (Throwable failure) {
                result.putString("error", failure.toString());
            }
            finish(code, result);
            return;
        }
        if (ambientLightFixture) {
            Bundle result = new Bundle();
            int code = Activity.RESULT_CANCELED;
            try {
                System.loadLibrary("lutinrs_runnable_demo");
                int status = verifyAmbientLightFixture(getTargetContext());
                if (status != 0) throw new IllegalStateException("native light fixture " + status);
                result.putString("lutinrs_native_ambient_light", "verified ordered virtual lux samples on an app NDK Looper with explicit disable");
                code = Activity.RESULT_OK;
            } catch (Throwable failure) {
                result.putString("error", failure.toString());
            }
            finish(code, result);
            return;
        }
        if (proximityFixture) {
            Bundle result = new Bundle();
            int code = Activity.RESULT_CANCELED;
            try {
                System.loadLibrary("lutinrs_runnable_demo");
                int status = verifyProximityFixture(getTargetContext());
                if (status != 0) throw new IllegalStateException("native proximity fixture " + status);
                result.putString("lutinrs_native_proximity",
                        "verified ordered injected proximity centimeters on a native app Looper and explicit disable");
                code = Activity.RESULT_OK;
            } catch (Throwable failure) {
                result.putString("error", failure.toString());
            }
            finish(code, result);
            return;
        }
        if (documentGrantPhase != null) {
            runDocumentGrantPhase();
            return;
        }
        Bundle result = new Bundle();
        int code = Activity.RESULT_CANCELED;
        try {
            CallEndpoint first = new CallEndpoint("test speaker 1", CallEndpoint.TYPE_SPEAKER,
                    ParcelUuid.fromString("00000000-0000-0000-0000-000000000001"));
            CallEndpoint second = new CallEndpoint("test speaker 2", CallEndpoint.TYPE_SPEAKER,
                    ParcelUuid.fromString("00000000-0000-0000-0000-000000000002"));
            CallEndpoint third = new CallEndpoint("test handset", CallEndpoint.TYPE_EARPIECE,
                    ParcelUuid.fromString("00000000-0000-0000-0000-000000000003"));
            if (CallControl.class.getMethod("setActive", Executor.class, OutcomeReceiver.class)
                        .getReturnType() != void.class
                    || CallControl.class.getMethod("setInactive", Executor.class, OutcomeReceiver.class)
                        .getReturnType() != void.class
                    || CallControl.class.getMethod("requestCallEndpointChange", CallEndpoint.class,
                            Executor.class, OutcomeReceiver.class).getReturnType() != void.class
                    || CallControl.class.getMethod("disconnect", DisconnectCause.class,
                            Executor.class, OutcomeReceiver.class).getReturnType() != void.class
                    || new DisconnectCause(DisconnectCause.LOCAL).getCode() != DisconnectCause.LOCAL
                    || CallControl.class.getMethod("answer", int.class, Executor.class,
                            OutcomeReceiver.class).getReturnType() != void.class
                    || CallEventCallback.class.getMethod("onMuteStateChanged", boolean.class)
                            .getReturnType() != void.class
                    || CallAttributes.class.getField("AUDIO_CALL").getInt(null) != CallAttributes.AUDIO_CALL
                    || TelecomManager.class.getMethod("addCall", CallAttributes.class, Executor.class,
                            OutcomeReceiver.class, CallControlCallback.class, CallEventCallback.class)
                            .getReturnType() != void.class) {
                throw new IllegalStateException("CallControl signatures");
            }
            if (AudioManager.OnCommunicationDeviceChangedListener.class
                    .getMethod("onCommunicationDeviceChanged", AudioDeviceInfo.class)
                    .getReturnType() != void.class
                    || AudioManager.class.getMethod("getCommunicationDevice")
                            .getReturnType() != AudioDeviceInfo.class
                    || AudioDeviceInfo.class.getMethod("getId").getReturnType() != int.class
                    || AudioDeviceInfo.class.getMethod("getType").getReturnType() != int.class) {
                throw new IllegalStateException("app communication route ABI");
            }
            Class<?> service = Class.forName("dev.lutinrs.runnable.InertTelecomBindingService",
                    true, getContext().getClassLoader());
            if (service.getSuperclass() != ConnectionService.class || Modifier.isAbstract(service.getModifiers())
                    || !Modifier.isPublic(service.getConstructor().getModifiers())
                    || service.getDeclaredMethods().length != 0
                    || service.getDeclaredConstructors().length != 1) {
                throw new IllegalStateException("inert binding service class shape");
            }
            Class<?> pfd = android.os.ParcelFileDescriptor.class;
            if (android.content.ContentResolver.class.getMethod("openFileDescriptor",
                        android.net.Uri.class, String.class).getReturnType() != pfd
                    || pfd.getMethod("getFd").getReturnType() != int.class
                    || pfd.getMethod("close").getReturnType() != void.class
                    || pfd.getMethod("closeWithError", String.class).getReturnType() != void.class) {
                throw new IllegalStateException("created document write descriptor ABI");
            }
            result.putString("lutinrs_document_writer", "verified platform resolver and reliable close ABI; no provider opened");
            System.loadLibrary("lutinrs_runnable_demo");
            AudioManager profileManager = getTargetContext().getSystemService(AudioManager.class);
            int sinks = 0;
            int profiles = 0;
            for (AudioDeviceInfo output : profileManager.getDevices(AudioManager.GET_DEVICES_OUTPUTS)) {
                if (output.isSink()) {
                    sinks++;
                    profiles += output.getAudioProfiles().size();
                }
            }
            int side51 = AudioFormat.CHANNEL_OUT_STEREO | AudioFormat.CHANNEL_OUT_FRONT_CENTER
                    | AudioFormat.CHANNEL_OUT_LOW_FREQUENCY
                    | AudioFormat.CHANNEL_OUT_SIDE_LEFT | AudioFormat.CHANNEL_OUT_SIDE_RIGHT;
            AudioManager.OnCommunicationDeviceChangedListener routeListener =
                    newCommunicationRouteFixture(getClass().getClassLoader());
            if (routeListener == null) throw new IllegalStateException("generated route listener not loaded");
            AudioDeviceInfo fixtureOutput = null;
            for (AudioDeviceInfo output : profileManager.getDevices(AudioManager.GET_DEVICES_OUTPUTS)) {
                if (output.isSink()) { fixtureOutput = output; break; }
            }
            if (fixtureOutput == null) throw new IllegalStateException("missing virtual output device");
            // Exact native ABI calls, independently of any real route event.
            routeListener.onCommunicationDeviceChanged(null);
            routeListener.onCommunicationDeviceChanged(fixtureOutput);
            if (communicationRouteFixtureCount() != 2)
                throw new IllegalStateException("wrong generated route callback arguments");
            // Register and remove this exact object. Do not request focus or a route.
            profileManager.addOnCommunicationDeviceChangedListener(getTargetContext().getMainExecutor(), routeListener);
            profileManager.removeOnCommunicationDeviceChangedListener(routeListener);
            result.putString("lutinrs_generated_communication_listener",
                    "verified Rust-generated route callback ABI and exact SDK add/remove without route changes");

            AudioManager.OnAudioFocusChangeListener focusListener = newAudioFocusFixture(getClass().getClassLoader());
            if (focusListener == null) throw new IllegalStateException("generated focus listener not loaded");
            android.media.AudioFocusRequest focusRequest = new android.media.AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT)
                    .setOnAudioFocusChangeListener(focusListener).build();
            if (focusRequest == null) throw new IllegalStateException("SDK rejected listener in AudioFocusRequest");
            focusListener.onAudioFocusChange(AudioManager.AUDIOFOCUS_GAIN);
            focusListener.onAudioFocusChange(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT);
            focusListener.onAudioFocusChange(Integer.MIN_VALUE);
            if (audioFocusFixtureCount() != 3) throw new IllegalStateException("wrong signed focus callback values");
            result.putString("lutinrs_generated_audio_focus_listener",
                    "verified Rust-generated signed focus callback and SDK request construction without requesting focus");

            String[] dialFixtureUris = { "tel:%2B12025550123", "tel:2025550123", null, "tel:2025550123",
                    "tel:*%2306%23", "tel:2025550123#", "tel://2025550123", "tel:%252B12025550123",
                    "content://fixture/2025550123", "tel:" + new String(new char[96]).replace('\0', '1'),
                    "tel:2025550123;ext=12", "tel:%00" };
            for (int scenario = 0; scenario < dialFixtureUris.length; ++scenario) {
                android.net.Uri data = dialFixtureUris[scenario] == null ? null : android.net.Uri.parse(dialFixtureUris[scenario]);
                android.content.Intent dial = new android.content.Intent(
                        scenario == 3 ? "android.intent.action.CALL" : "android.intent.action.DIAL", data);
                if (verifyIncomingDial(dial, scenario) != 0)
                    throw new IllegalStateException("incoming dial classification " + scenario);
            }
            result.putString("lutinrs_incoming_dial_prefill",
                    "verified platform URI plain dial prefill classification without launching a dialer");
            int outputProfileStatus = verifyOutputProfiles(getTargetContext(), sinks, profiles,
                    AudioFormat.ENCODING_PCM_16BIT, AudioFormat.ENCODING_PCM_FLOAT,
                    AudioProfile.AUDIO_ENCAPSULATION_TYPE_NONE, AudioFormat.CHANNEL_OUT_STEREO,
                    AudioFormat.CHANNEL_OUT_5POINT1, side51);
            if (outputProfileStatus != 0) throw new IllegalStateException("audio output profile snapshot: " + outputProfileStatus);
            result.putString("lutinrs_audio_output_profiles", "verified connected output profile snapshot without capture or routing on ART");
            result.putString("lutinrs_pcm_output_profile_request", "verified Rust PCM encoding and stereo/back/side positions against Android SDK without playback");
            android.net.Uri neverGranted = android.net.Uri.parse(
                    "content://dev.lutinrs.runnable.fixture.save/never-granted");
            android.content.Intent syntheticGrant = new android.content.Intent().setData(neverGranted)
                    .addFlags(android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION
                            | android.content.Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION);
            boolean refusedGrant = false;
            try {
                int status = verifyMissingDocumentGrant(getTargetContext(), syntheticGrant);
                throw new IllegalStateException("unoffered platform grant was not refused: " + status);
            } catch (SecurityException expected) {
                refusedGrant = true;
            }
            if (!refusedGrant) throw new IllegalStateException("unoffered platform grant was accepted");
            for (android.content.UriPermission permission :
                    getTargetContext().getContentResolver().getPersistedUriPermissions()) {
                if (permission.getUri().equals(neverGranted))
                    throw new IllegalStateException("synthetic result altered platform grant state");
            }
            result.putString("lutinrs_document_persist_refusal",
                    "verified ART refuses unoffered document READ even when an Intent advertises flags");
            DocumentSaveFixtureProvider.verify(getTargetContext(), false);
            DocumentSaveFixtureProvider.verify(getTargetContext(), true);
            result.putString("lutinrs_reliable_document_save", "verified exact synthetic write and provider error on ART");
            DocumentSaveFixtureProvider.verifyTreeChildren(getTargetContext());
            result.putString("lutinrs_document_tree_children",
                    "verified bounded tree metadata, exact cursor cleanup and real resolver query cancellation");
            DocumentSaveFixtureProvider.verifySavedFileRanges(getTargetContext());
            result.putString("lutinrs_document_file_range_save",
                    "verified positioned file-range save and reliable provider error on a shortened source");
            DocumentSaveFixtureProvider.verifyImports(getTargetContext());
            DocumentSaveFixtureProvider.verifyMime(getTargetContext());
            result.putString("lutinrs_document_mime", "verified exact provider MIME, null and invalid replies without query or content open on ART");
            DocumentSaveFixtureProvider.verifyMetadata(getTargetContext());
            result.putString("lutinrs_document_metadata", "verified one metadata query, provider Unicode and size, bounded names and cursor cleanup on ART");
            DocumentSaveFixtureProvider.verifyMetadataBudget(getTargetContext());
            result.putString("lutinrs_document_metadata_budget", "verified over-budget document name omitted without discarding size or opening content");
            DocumentSaveFixtureProvider.verifyMetadataScratch(getTargetContext());
            result.putString("lutinrs_document_metadata_scratch", "verified JNI string scratch boundary and strict UTF-16 decoding");
            DocumentSaveFixtureProvider.verifySlices(getTargetContext());
            DocumentSaveFixtureProvider.verifyPendingSliceOpenCancel(getTargetContext());
            result.putString("lutinrs_document_slice_cancel", "verified one-shot selected window open, pre-cancel and pending cancellation without publication on ART");
            result.putString("lutinrs_document_slice", "verified declared subsection and bounded unknown whole regular file, with provider close on ART");
            result.putString("lutinrs_document_subslice", "verified nested bounded reads of an app-selected provider window without exposing neighboring bytes");
            result.putString("lutinrs_document_read_ahead", "verified native read-ahead hint remains within the selected provider document window");
            result.putString("lutinrs_document_scatter", "verified native document scatter read preserves subsection and unused caller bytes");
            DocumentSaveFixtureProvider.verifyPipeReads(getTargetContext());
            result.putString("lutinrs_document_pipe_cancel", "verified exact-limit EOF, overflow, peer error, deadline and cancel before writer release on ART");
            DocumentSaveFixtureProvider.verifyPreCanceledOpen(getTargetContext());
            DocumentSaveFixtureProvider.verifyPendingOpenCancel(getTargetContext());
            result.putString("lutinrs_document_import_session", "verified one Rust cancel session across provider open and FIFO read on ART");
            result.putString("lutinrs_document_open_cancel", "verified pre-cancel, cancel during provider open and one-shot reuse rejection on ART");
            result.putString("lutinrs_reliable_document_import", "verified exact bounded staged import, failed pipe and no replacement on ART");
            // A different object, label and ParcelUuid object with the same
            // value models independently parceled callback metadata.
            CallEndpoint reported = new CallEndpoint("reported speaker", CallEndpoint.TYPE_SPEAKER,
                    ParcelUuid.fromString("00000000-0000-0000-0000-000000000002"));
            CallEndpoint unmatched = new CallEndpoint("unknown speaker", CallEndpoint.TYPE_SPEAKER,
                    ParcelUuid.fromString("00000000-0000-0000-0000-000000000004"));
            disconnectAcks = 0;
            int disconnectVerification = verifyDisconnectRequest(
                    new DisconnectCause(DisconnectCause.REMOTE), this, new Object());
            if (disconnectVerification == 0 && disconnectAcks != 1) disconnectVerification = 6;
            int verification = verifyChoices(Arrays.asList(first, second, third),
                    Arrays.asList(second, first, third), first, second, third, reported, unmatched,
                    Arrays.asList(second, reported));
            int failureVerification = verifyFailureCodes(
                    new CallException(null, CallException.CODE_CALL_IS_NOT_BEING_TRACKED),
                    new CallException(null, CallException.CODE_OPERATION_TIMED_OUT));
            if (ConnectivityManager.class.getMethod("registerDefaultNetworkCallback",
                        ConnectivityManager.NetworkCallback.class).getReturnType() != void.class
                    || ConnectivityManager.class.getMethod("unregisterNetworkCallback",
                        ConnectivityManager.NetworkCallback.class).getReturnType() != void.class) {
                throw new IllegalStateException("default network callback ABI");
            }
            ConnectivityManager.NetworkCallback callback = newNetworkFixture(getContext().getClassLoader());
            if (callback == null || callback.getClass().getSuperclass() != ConnectivityManager.NetworkCallback.class) {
                throw new IllegalStateException("generated network superclass or JNI construction");
            }
            // Deliberately synthetic: verify only virtual dispatch and ABI
            // order, not a network or framework callback delivery.
            callback.onAvailable(null);
            callback.onCapabilitiesChanged(null, null);
            callback.onLost(null);
            if (networkFixtureCount() != 3) {
                throw new IllegalStateException("generated network dispatch");
            }
            int network = verifyNetworkRefusal(getTargetContext(), callback);
            int camera = verifyConfiguredCamera();
            final boolean hasIntrinsics = camera == 0 || camera == 53;
            final boolean hasLegacyLensFit = camera == 0 || camera == 52;
            final boolean cameraVerified = hasIntrinsics || hasLegacyLensFit || camera == 54;
            int memory = checkSharedMemoryHandoff();
            int hardware = checkHardwareBufferHandoff();
            int motion = checkMotionEventCopy();
            int surface = verifySurfaceHandoff();
            int redraw = verifyOwnWindowRedraw();
            if (redraw == 0) result.putString("lutinrs_window_redraw", "verified first-frame expansion and a bounded partial redraw tile on an app-owned RGBA surface");
            else result.putInt("lutinrs_window_redraw_error", redraw);
            if (redraw == 0) {
                result.putString("lutinrs_window_uniform_redraw", "verified uniform RGBA8888 fills the actual redraw rectangle without touching neighboring pixels");
                result.putString("lutinrs_window_preallocation",
                        "verified bounded own-window preallocation hint without changed geometry or an extra frame");
                result.putString("lutinrs_window_region", "verified RGBA8888 subregion fill respects the active redraw and preserves other pixels");
            }
            int texture = verifySurfaceTextureProducer();
            int producerFence = checkOwnYuvProducerFence();
            int p010 = checkOwnP010Producer();
            if (p010 == 0) {
                result.putString("lutinrs_native_p010_queue", "verified actual app-written P010 slot on ART");
            } else if (p010 == 100) {
                result.putString("lutinrs_native_p010_queue_unavailable", "CPU allocation not advertised");
            } else result.putInt("lutinrs_native_p010_queue_failure", p010);
            if (producerFence == 0) {
                result.putString("lutinrs_yuv_producer_fence", "received a real producer sync-file before accessing the app YUV frame");
                result.putString("lutinrs_yuv_cancel_wait", "verified cancelled YUV wait retains the same producer fence and exact frame bytes");
            } else result.putInt("lutinrs_yuv_producer_fence_failure", producerFence);

            if (texture == 0) result.putString("lutinrs_surface_texture", "verified retained app SurfaceTexture producer and Java lifetime on ART");
            else result.putInt("lutinrs_surface_texture_failure", texture);
            if (surface == 0) {
                result.putString("lutinrs_java_surface", "verified independent app Surface references across JNI on ART");
                result.putString("lutinrs_native_buffer_rotation", "applied and cleared native rotation on a private producer");
            }
            else result.putInt("lutinrs_java_surface_failure", surface);
            if (motion == 0) result.putString("lutinrs_java_motion", "verified native app MotionEvent copy and batched axes after recycle on ART");
            else result.putInt("lutinrs_java_motion_failure", motion);
            if (android.os.Build.VERSION.SDK_INT >= 35) {
                int javaPeer = checkJavaMotionPeer();
                if (javaPeer == 0) result.putString("lutinrs_java_motion_peer", "verified native app motion remains independent after copying back into Java");
                else result.putInt("lutinrs_java_motion_peer_failure", javaPeer);
            }
            if (android.os.Build.VERSION.SDK_INT >= 33) {
                int classification = checkMotionClassification();
                if (classification == 0) result.putString("lutinrs_motion_classification", "verified NDK classifies an ordinary app motion event the same as the SDK");
                else result.putInt("lutinrs_motion_classification_failure", classification);
                int buttonEdge = checkNativeButtonEdge();
                if (buttonEdge == 0) result.putString("lutinrs_motion_button_edge", "verified native button getter is skipped for move and rejects a synthetic edge with no action button");
                else result.putInt("lutinrs_motion_button_edge_failure", buttonEdge);
            }
            int keyCharacter = checkOwnKeyCharacter();
            if (keyCharacter == 0) result.putString("lutinrs_java_key_character", "verified app key character mapping with recorded and explicit meta state on ART");
            else result.putInt("lutinrs_java_key_character_failure", keyCharacter);
            int deadKey = verifyOwnDeadKey();
            if (deadKey == 0) result.putString("lutinrs_java_dead_key", "verified native calls to Android dead-key composition distinguish composed and uncombined characters");
            else result.putInt("lutinrs_java_dead_key_failure", deadKey);
            int byteRegion = verifyAppByteRegion(
                    new byte[]{0x55, 0, (byte) 0x80, (byte) 0xff, 0x41, 0x66}, new int[]{0});
            if (byteRegion == 0) result.putString("lutinrs_java_byte_region", "verified JNI byte array subsection copies into caller storage and preserves sentinel bytes");
            else result.putInt("lutinrs_java_byte_region_failure", byteRegion);
            byte[] writeTarget = new byte[6];
            Arrays.fill(writeTarget, (byte) 0x72);
            int[] wrongTarget = new int[]{91};
            int byteWrite = verifyAppByteWrite(writeTarget, wrongTarget);
            if (byteWrite == 0
                    && Arrays.equals(writeTarget, new byte[]{0x72, 0x72, 0, (byte) 0x80, (byte) 0xff, 0x72})
                    && wrongTarget[0] == 91) {
                result.putString("lutinrs_java_byte_write", "verified JNI byte array subsection writes only the requested Java bytes");
            } else {
                result.putInt("lutinrs_java_byte_write_failure", byteWrite);
            }
            int softwareBitmap = checkAppSoftwareBitmap();
            if (softwareBitmap == 0) result.putString("lutinrs_app_bitmap_rows", "verified visible software Bitmap RGBA rows in place with checked type format and extent");
            else result.putInt("lutinrs_app_bitmap_rows_failure", softwareBitmap);
            int hardwareBitmap = checkAppHardwareBitmap();
            if (hardwareBitmap == 0) result.putString("lutinrs_app_bitmap_hardware", "verified the same app hardware Bitmap allocation remains describable after Java owners close");
            else result.putInt("lutinrs_app_bitmap_hardware_failure", hardwareBitmap);
            int bitmapUnwind = checkBitmapUnwind();
            if (bitmapUnwind == 0) result.putString("lutinrs_app_bitmap_unwind", "verified NDK Bitmap unlock during Rust unwind without changing pixel bytes");
            else result.putInt("lutinrs_app_bitmap_unwind_failure", bitmapUnwind);
            int bitmapEdit = checkBitmapRowsEdit();
            if (bitmapEdit == 0) result.putString("lutinrs_app_bitmap_edit", "verified exclusive software Bitmap row write with immutable and short-budget rejection");
            else result.putInt("lutinrs_app_bitmap_edit_failure", bitmapEdit);
            int workerSleep = verifyNativeWorkerSleep();
            if (workerSleep == 0) result.putString("lutinrs_native_worker_sleep", "verified absolute worker sleep expires on both elapsed clocks without timerfds");
            else result.putInt("lutinrs_native_worker_sleep_failure", workerSleep);
            int cadence = verifyNativeCadence();
            if (cadence == 0) result.putString("lutinrs_native_cadence", "verified constant-time absolute cadence preserves phase after a synthetic long delay");
            else result.putInt("lutinrs_native_cadence_failure", cadence);
            int directBytes = checkAppDirectBytes();
            if (directBytes == 0) result.putString("lutinrs_direct_bytes", "verified scoped direct ByteBuffer borrowing uses exact position and limit and rejects heap and wrong types");
            else result.putInt("lutinrs_direct_bytes_failure", directBytes);
            if (directBytes == 0) result.putString("lutinrs_direct_bytes_mut", "verified scoped writable direct ByteBuffer modifies only remaining bytes and refuses readonly views");
            int ownKey = checkOwnKeyEventCopy();
            if (ownKey == 0) result.putString("lutinrs_java_key", "verified app key metadata including device scan and flags with wrong Java type refusal on ART");
            else result.putInt("lutinrs_java_key_failure", ownKey);
            int multiMotion = checkMultiMotionEventCopy();
            if (multiMotion == 0) result.putString("lutinrs_java_multi_motion", "verified stable pointer IDs across both event orders, coordinate history and native gesture metadata on ART");
            else result.putInt("lutinrs_java_multi_motion_error", multiMotion);
            int contactChanges = checkMotionContactChanges();
            if (contactChanges == 0) result.putString("lutinrs_java_contact_changes", "verified app contact edges distinguish pointer cancellation from a normal release and gesture cancellation on ART");
            else result.putInt("lutinrs_java_contact_changes_error", contactChanges);
            if (hardware == 0) {
                result.putString("lutinrs_java_hardware_buffer", "verified independent app HardwareBuffer owners across JNI on ART");
                result.putString("lutinrs_hardware_buffer_identity", "same allocation across JNI handoffs with different identity for a separate allocation");
            } else result.putInt("lutinrs_java_hardware_buffer_failure", hardware);
            int hardwareRegion = verifyHardwareWriteRegion();
            if (hardwareRegion == 0) {
                result.putString("lutinrs_native_hardware_write_region",
                        "verified packed app buffer region writes and unchanged outside pixels");
                result.putString("lutinrs_native_hardware_read_region",
                        "verified initialized rectangle-only reads and padded output with no partial copy");
                result.putString("lutinrs_native_hardware_strided_region",
                        "verified strided row copy without padding and no writes from truncated input");
            } else result.putInt("lutinrs_native_hardware_write_region_failure", hardwareRegion);
            if (memory == 0) result.putString("lutinrs_java_shared_memory", "verified independent native duplicate of app-owned Java SharedMemory on ART");
            else result.putInt("lutinrs_java_shared_memory_failure", memory);
            if (cameraVerified) {
                result.putString("lutinrs_camera_ae_rates", "verified advertised native auto-exposure FPS ranges survived copy without capture");
                result.putString("lutinrs_camera_output_capacity", "verified native output stream count limits survived copy without capture");
                result.putString("lutinrs_camera_pipeline", "verified native request pipeline limits survived copy without capture");
                result.putString("lutinrs_camera_timing", "verified native camera output timing by format and size on copied metadata");
                result.putString("lutinrs_camera_placement", "verified lens facing sensor orientation and hardware level on copied native metadata");
                result.putString("lutinrs_camera_manual_preflight", "verified native manual capability and exact stream preflight without capture");
                result.putString("lutinrs_camera_zoom", "verified native camera zoom and crop preflight on copied metadata without capture");
                result.putString("lutinrs_camera_ae_compensation", "verified native AE compensation range and rational step against Camera2 without capture");
                result.putString("lutinrs_camera_auto_locks", "verified native AE and AWB lock availability and exact request bytes without capture");
                result.putString("lutinrs_camera_focus_limits", "verified native lens focus limits and calibration against Camera2 without capture");
                result.putString("lutinrs_camera_raw_static_levels", "verified native static RAW sensor metadata against Camera2 without opening a camera");
                result.putString("lutinrs_camera_lens_pose", "verified lens extrinsics and independent tag absence against Camera2 without capture");
                int poseTransform = verifyLensPoseTransform();
                if (poseTransform == 0) result.putString("lutinrs_camera_pose_math", "verified normalized camera rotation and exact-origin round trip with synthetic lens pose");
                else result.putInt("lutinrs_camera_pose_math_failure", poseTransform);
                result.putString("lutinrs_camera_test_patterns", "verified native sensor test pattern catalog agrees with Camera2 without enabling a pattern");
                int solid = verifySolidColorMetadataWords(0x00c00000, 0x55400000, 0x80000000, 0xffc00000);
                if (solid == 0) result.putString("lutinrs_camera_solid_words", "verified unsigned RAW10 solid-color words in Android channel order without a camera request");
                else result.putInt("lutinrs_camera_solid_words_failure", solid);
                int bayer = verifyStaticBayerRange();
                if (bayer == 0) result.putString("lutinrs_camera_static_bayer_range", "verified Bayer static black code lookup with odd RAW subcrop parity and invalid white refusal");
                else result.putInt("lutinrs_camera_static_bayer_range_failure", bayer);
                result.putString("lutinrs_camera_stabilization", "verified separate native video and optical stabilization modes against Camera2 without capture");
                result.putString("lutinrs_camera_metering", "verified native camera metering limits against Camera2 and packed caller-owned request words without capture");
                result.putString("lutinrs_camera_manual_limits", "verified native manual sensor limits survived metadata copy without capture");
                result.putString("lutinrs_camera_sensor_arrays", "verified native sensor array bounds survived metadata copy without capture");
                result.putString("lutinrs_camera_sensor_origin", "verified synthetic pinhole pixel centers with virtual sensor bounds without capture");
                result.putString("lutinrs_camera_timestamp_domain", "verified native sensor timestamp source survived metadata copy");
                result.putString("lutinrs_camera_metadata", "verified native virtual camera static metadata copy and stream tuples without capture");
                result.putString("lutinrs_camera_availability", "verified selected virtual camera readiness after native unsubscribe and resubscribe");
                result.putString("lutinrs_camera_mandatory_stream_catalog",
                        "verified virtual camera concurrent template availability against the SDK without opening it");
                result.putString("lutinrs_camera_concurrent_pair", "verified public concurrent camera pair advertisement against the API 35 virtual device without opening cameras");
                result.putString("lutinrs_camera_logical_topology", "verified native and SDK virtual camera logical membership count without opening it");
                result.putString("lutinrs_camera_extended_wake",
                        "verified extended NDK readiness wake and re-registration without opening a camera");
                result.putString("lutinrs_camera_wake", "verified selected virtual camera readiness woke the owned native Looper");
                result.putString("lutinrs_camera_intrinsics", hasIntrinsics
                    ? "verified copied virtual camera intrinsics and pinhole projection without capture"
                    : "verified pinhole projection; calibration not visible to the permission-free test app");
                result.putString("lutinrs_camera_legacy_fit", hasLegacyLensFit
                    ? "verified copied virtual legacy lens fit and corrected-to-source mapping"
                    : "verified legacy mapping; fit not visible to the permission-free test app");
            } else {
                result.putInt("camera_metadata_verification_status", camera);
            }
            if (verification == 0 && failureVerification == 0 && disconnectVerification == 0 && network == 0 && producerFence == 0 && (p010 == 0 || p010 == 100)) {
                if (cameraVerified && memory == 0 && hardware == 0 && hardwareRegion == 0 && motion == 0 && surface == 0 && texture == 0) code = Activity.RESULT_OK;
                result.putString("lutinrs_network_dex", "verified Rust-generated NetworkCallback construction and dispatch on ART");
                result.putString("lutinrs_network_callback", "verified default-network ABI and permission refusal on ART");
                result.putString("lutinrs_voip", "verified exact native VoIP endpoint choices on ART");
                result.putString("lutinrs_communication_route_abi", "verified public AudioManager route observation signatures without audio");
                result.putString("lutinrs_voip_control_abi", "verified CallControl descriptors on ART");
                result.putString("lutinrs_voip_catalog", "verified fresh app VoIP route choices on ART");
                result.putString("lutinrs_voip_current_endpoint", "matched opaque endpoint identity across wrappers and rejected ambiguous choices");
                result.putString("lutinrs_voip_route_abi", "verified CallEndpoint request descriptor on ART");
                result.putString("lutinrs_voip_disconnect_reason", "verified actual Android DisconnectCause and once-only synthetic acknowledgement");
                result.putString("lutinrs_voip_callback_budget", "expired own Consumer was not invoked on ART");
                result.putString("lutinrs_voip_disconnect_abi", "verified local VoIP disconnect descriptor on ART");
                result.putString("lutinrs_voip_failure", "verified native CallException codes on ART");
                result.putString("lutinrs_voip_answer_abi", "verified audio-only VoIP answer descriptor on ART");
                result.putString("lutinrs_voip_admission_abi", "verified app-call admission descriptor on ART");
                result.putString("lutinrs_voip_inert_service", "verified inert Telecom binding class on ART");
            } else {
                result.putInt("native_verification_status", verification);
                result.putInt("network_verification_status", network);
                result.putInt("failure_verification_status", failureVerification);
                result.putInt("disconnect_verification_status", disconnectVerification);
            }
        } catch (ReflectiveOperationException | CameraAccessException | IOException | ErrnoException | RuntimeException | LinkageError exception) {
            result.putString("failure", exception.getClass().getSimpleName());
        }
        finish(code, result);
    }
}
