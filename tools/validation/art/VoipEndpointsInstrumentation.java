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
import java.util.Arrays;
import java.util.List;

/** Disposable API 34+ fixture: no Telecom service, permissions or call. */
public final class VoipEndpointsInstrumentation extends Instrumentation {
    private static native int verifyChoices(List<?> available, List<?> replacement, CallEndpoint first,
            CallEndpoint second, CallEndpoint third);

    private static native int verifyFailureCodes(CallException notTracked, CallException timedOut);

    private static native int verifyNetworkRefusal(Context context,
            ConnectivityManager.NetworkCallback callback);

    private static native ConnectivityManager.NetworkCallback newNetworkFixture(ClassLoader loader);
    private static native int networkFixtureCount();
    private static native int verifyStaticCameraMetadata(int fixtureId);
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

    private int verifyConfiguredCamera() throws CameraAccessException {
        CameraManager manager = getTargetContext().getSystemService(CameraManager.class);
        if (manager == null) return 21;
        String[] fixtures = manager.getCameraIdList();
        if (fixtures.length != 1) return fixtures.length == 0 ? 22 : 23;
        // A single, non-removable emulated camera has a canonical numeric ID.
        // Test-only selection; the library never enumerates devices.
        String fixture = fixtures[0];
        if (!fixture.matches("0|[1-9][0-9]{0,4}")) return 24;
        return verifyStaticCameraMetadata(Integer.parseInt(fixture));
    }

    @Override public void onCreate(Bundle arguments) {
        super.onCreate(arguments);
        start();
    }

    @Override public void onStart() {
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
                    || CallAttributes.class.getField("AUDIO_CALL").getInt(null) != CallAttributes.AUDIO_CALL
                    || TelecomManager.class.getMethod("addCall", CallAttributes.class, Executor.class,
                            OutcomeReceiver.class, CallControlCallback.class, CallEventCallback.class)
                            .getReturnType() != void.class) {
                throw new IllegalStateException("CallControl signatures");
            }
            Class<?> service = Class.forName("dev.lutinrs.runnable.InertTelecomBindingService",
                    true, getContext().getClassLoader());
            if (service.getSuperclass() != ConnectionService.class || Modifier.isAbstract(service.getModifiers())
                    || !Modifier.isPublic(service.getConstructor().getModifiers())
                    || service.getDeclaredMethods().length != 0
                    || service.getDeclaredConstructors().length != 1) {
                throw new IllegalStateException("inert binding service class shape");
            }
            System.loadLibrary("lutinrs_runnable_demo");
            int verification = verifyChoices(Arrays.asList(first, second, third), Arrays.asList(second, first, third), first, second, third);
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
            int memory = checkSharedMemoryHandoff();
            int hardware = checkHardwareBufferHandoff();
            int motion = checkMotionEventCopy();
            int surface = verifySurfaceHandoff();
            int texture = verifySurfaceTextureProducer();
            if (texture == 0) result.putString("lutinrs_surface_texture", "verified retained app SurfaceTexture producer and Java lifetime on ART");
            else result.putInt("lutinrs_surface_texture_failure", texture);
            if (surface == 0) result.putString("lutinrs_java_surface", "verified independent app Surface references across JNI on ART");
            else result.putInt("lutinrs_java_surface_failure", surface);
            if (motion == 0) result.putString("lutinrs_java_motion", "verified native app MotionEvent copy and history after recycle on ART");
            else result.putInt("lutinrs_java_motion_failure", motion);
            if (hardware == 0) {
                result.putString("lutinrs_java_hardware_buffer", "verified independent app HardwareBuffer owners across JNI on ART");
                result.putString("lutinrs_hardware_buffer_identity", "same allocation across JNI handoffs with different identity for a separate allocation");
            } else result.putInt("lutinrs_java_hardware_buffer_failure", hardware);
            if (memory == 0) result.putString("lutinrs_java_shared_memory", "verified independent native duplicate of app-owned Java SharedMemory on ART");
            else result.putInt("lutinrs_java_shared_memory_failure", memory);
            if (camera == 0) {
                result.putString("lutinrs_camera_timing", "verified native camera output timing by format and size on copied metadata");
                result.putString("lutinrs_camera_metadata", "verified native virtual camera static metadata copy and stream tuples without capture");
            } else {
                result.putInt("camera_metadata_verification_status", camera);
            }
            if (verification == 0 && failureVerification == 0 && network == 0) {
                if (camera == 0 && memory == 0 && hardware == 0 && motion == 0 && surface == 0 && texture == 0) code = Activity.RESULT_OK;
                result.putString("lutinrs_network_dex", "verified Rust-generated NetworkCallback construction and dispatch on ART");
                result.putString("lutinrs_network_callback", "verified default-network ABI and permission refusal on ART");
                result.putString("lutinrs_voip", "verified exact native VoIP endpoint choices on ART");
                result.putString("lutinrs_voip_control_abi", "verified CallControl descriptors on ART");
                result.putString("lutinrs_voip_catalog", "verified fresh app VoIP route choices on ART");
                result.putString("lutinrs_voip_route_abi", "verified CallEndpoint request descriptor on ART");
                result.putString("lutinrs_voip_disconnect_abi", "verified local VoIP disconnect descriptor on ART");
                result.putString("lutinrs_voip_failure", "verified native CallException codes on ART");
                result.putString("lutinrs_voip_answer_abi", "verified audio-only VoIP answer descriptor on ART");
                result.putString("lutinrs_voip_admission_abi", "verified app-call admission descriptor on ART");
                result.putString("lutinrs_voip_inert_service", "verified inert Telecom binding class on ART");
            } else {
                result.putInt("native_verification_status", verification);
                result.putInt("network_verification_status", network);
                result.putInt("failure_verification_status", failureVerification);
            }
        } catch (ReflectiveOperationException | CameraAccessException | ErrnoException | RuntimeException | LinkageError exception) {
            result.putString("failure", exception.getClass().getSimpleName());
        }
        finish(code, result);
    }
}
