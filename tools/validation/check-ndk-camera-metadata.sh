#!/usr/bin/env sh
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <camera/NdkCameraManager.h>
#include <stddef.h>
#include <type_traits>

static_assert(sizeof(camera_status_t) == sizeof(int32_t));
static_assert(offsetof(ACameraIdList, numCameras) == 0);
static_assert(offsetof(ACameraIdList, cameraIds) == (sizeof(void*) == 8 ? 8 : 4));
static_assert(sizeof(ACameraIdList) == 2 * sizeof(void*));
using AvailabilityHook = void (*)(void*, const char*);
using AvailabilityTable = ACameraManager_AvailabilityCallbacks;
static_assert(offsetof(AvailabilityTable, context) == 0);
static_assert(offsetof(AvailabilityTable, onCameraAvailable) == sizeof(void*));
static_assert(offsetof(AvailabilityTable, onCameraUnavailable) == 2 * sizeof(void*));
static_assert(sizeof(AvailabilityTable) == 3 * sizeof(void*));
static_assert(std::is_same_v<decltype(AvailabilityTable::onCameraAvailable), AvailabilityHook>);
static_assert(std::is_same_v<decltype(AvailabilityTable::onCameraUnavailable), AvailabilityHook>);
static_assert(std::is_same_v<decltype(&ACameraManager_registerAvailabilityCallback),
                             camera_status_t (*)(ACameraManager*, const AvailabilityTable*)>);
static_assert(std::is_same_v<decltype(&ACameraManager_unregisterAvailabilityCallback),
                             camera_status_t (*)(ACameraManager*, const AvailabilityTable*)>);
static_assert(std::is_same_v<decltype(ACameraIdList::cameraIds), const char**>);
static_assert(std::is_same_v<decltype(&ACameraManager_getCameraIdList),
                             camera_status_t (*)(ACameraManager*, ACameraIdList**)>);
static_assert(std::is_same_v<decltype(&ACameraManager_deleteCameraIdList),
                             void (*)(ACameraIdList*)>);
static_assert(ACAMERA_OK == 0 && ACAMERA_ERROR_METADATA_NOT_FOUND == -10004);
static_assert(ACAMERA_TYPE_BYTE == 0 && ACAMERA_TYPE_INT32 == 1 && ACAMERA_TYPE_FLOAT == 2);
static_assert(ACAMERA_TYPE_INT64 == 3 && ACAMERA_TYPE_DOUBLE == 4 && ACAMERA_TYPE_RATIONAL == 5);
static_assert(ACAMERA_REQUEST_PIPELINE_DEPTH == 0x000c0009);
static_assert(ACAMERA_REQUEST_PIPELINE_MAX_DEPTH == 0x000c000a);
static_assert(ACAMERA_SYNC_FRAME_NUMBER == 0x00170000 && ACAMERA_SYNC_MAX_LATENCY == 0x00170001);
static_assert(ACAMERA_SYNC_MAX_LATENCY_PER_FRAME_CONTROL == 0 && ACAMERA_SYNC_MAX_LATENCY_UNKNOWN == -1);
static_assert(ACAMERA_SYNC_FRAME_NUMBER_CONVERGING == -1 && ACAMERA_SYNC_FRAME_NUMBER_UNKNOWN == -2);
static_assert(ACAMERA_REQUEST_AVAILABLE_CAPABILITIES == 0x000c000c &&
              ACAMERA_REQUEST_AVAILABLE_CAPABILITIES_MANUAL_SENSOR == 1);
static_assert(ACAMERA_REQUEST_MAX_NUM_OUTPUT_STREAMS == 0x000c0006);
static_assert(ACAMERA_REQUEST_AVAILABLE_DYNAMIC_RANGE_PROFILES_MAP == 0x000c0013);
static_assert(ACAMERA_REQUEST_AVAILABLE_DYNAMIC_RANGE_PROFILES_MAP_STANDARD == 1 &&
              ACAMERA_REQUEST_AVAILABLE_DYNAMIC_RANGE_PROFILES_MAP_HLG10 == 2 &&
              ACAMERA_REQUEST_AVAILABLE_DYNAMIC_RANGE_PROFILES_MAP_HDR10 == 4 &&
              ACAMERA_REQUEST_AVAILABLE_DYNAMIC_RANGE_PROFILES_MAP_HDR10_PLUS == 8);
static_assert(ACAMERA_CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES == 0x00010014);
static_assert(ACAMERA_LENS_INFO_HYPERFOCAL_DISTANCE == 0x00090004 &&
              ACAMERA_LENS_INFO_MINIMUM_FOCUS_DISTANCE == 0x00090005 &&
              ACAMERA_LENS_INFO_FOCUS_DISTANCE_CALIBRATION == 0x00090007 &&
              ACAMERA_LENS_INFO_FOCUS_DISTANCE_CALIBRATION_UNCALIBRATED == 0 &&
              ACAMERA_LENS_INFO_FOCUS_DISTANCE_CALIBRATION_APPROXIMATE == 1 &&
              ACAMERA_LENS_INFO_FOCUS_DISTANCE_CALIBRATION_CALIBRATED == 2);
static_assert(ACAMERA_CONTROL_AVAILABLE_VIDEO_STABILIZATION_MODES == 0x0001001a &&
              ACAMERA_LENS_INFO_AVAILABLE_OPTICAL_STABILIZATION == 0x00090003 &&
              ACAMERA_CONTROL_VIDEO_STABILIZATION_MODE == 0x00010011 &&
              ACAMERA_LENS_OPTICAL_STABILIZATION_MODE == 0x00080004 &&
              ACAMERA_CONTROL_VIDEO_STABILIZATION_MODE_PREVIEW_STABILIZATION == 2);
static_assert(ACAMERA_CONTROL_AE_LOCK_AVAILABLE == 0x00010024 &&
              ACAMERA_CONTROL_AWB_LOCK_AVAILABLE == 0x00010025 &&
              ACAMERA_CONTROL_AE_LOCK == 0x00010002 &&
              ACAMERA_CONTROL_AWB_LOCK == 0x0001000a);
static_assert(ACAMERA_CONTROL_AE_COMPENSATION_RANGE == 0x00010015 &&
              ACAMERA_CONTROL_AE_COMPENSATION_STEP == 0x00010016 &&
              ACAMERA_CONTROL_AE_EXPOSURE_COMPENSATION == 0x00010001);
static_assert(ACAMERA_CONTROL_ZOOM_RATIO_RANGE == 0x0001002e);
static_assert(ACAMERA_CONTROL_MAX_REGIONS == 0x0001001c &&
              ACAMERA_CONTROL_AE_REGIONS == 0x00010004 &&
              ACAMERA_CONTROL_AWB_REGIONS == 0x0001000c &&
              ACAMERA_CONTROL_AF_REGIONS == 0x00010008);
static_assert(ACAMERA_SCALER_AVAILABLE_MAX_DIGITAL_ZOOM == 0x000d0004);
static_assert(ACAMERA_SCALER_CROPPING_TYPE == 0x000d000d);
static_assert(ACAMERA_SCALER_CROPPING_TYPE_CENTER_ONLY == 0 && ACAMERA_SCALER_CROPPING_TYPE_FREEFORM == 1);
static_assert(ACAMERA_SCALER_AVAILABLE_STREAM_CONFIGURATIONS == 0x000d000a);
static_assert(ACAMERA_SCALER_AVAILABLE_MIN_FRAME_DURATIONS == 0x000d000b);
static_assert(ACAMERA_SCALER_AVAILABLE_STALL_DURATIONS == 0x000d000c);
static_assert(ACAMERA_SENSOR_TEST_PATTERN_DATA==0x000e0017 && ACAMERA_SENSOR_TEST_PATTERN_MODE==0x000e0018 &&
              ACAMERA_SENSOR_AVAILABLE_TEST_PATTERN_MODES==0x000e0019 &&
              ACAMERA_SENSOR_TEST_PATTERN_MODE_OFF==0 && ACAMERA_SENSOR_TEST_PATTERN_MODE_SOLID_COLOR==1 &&
              ACAMERA_SENSOR_TEST_PATTERN_MODE_COLOR_BARS==2 &&
              ACAMERA_SENSOR_TEST_PATTERN_MODE_COLOR_BARS_FADE_TO_GRAY==3 &&
              ACAMERA_SENSOR_TEST_PATTERN_MODE_PN9==4 && ACAMERA_SENSOR_TEST_PATTERN_MODE_CUSTOM1==256,
              "sensor test pattern tag and values");
static_assert(ACAMERA_SENSOR_INFO_COLOR_FILTER_ARRANGEMENT==0x000f0002 &&
              ACAMERA_SENSOR_BLACK_LEVEL_PATTERN==0x000e000c && ACAMERA_SENSOR_INFO_WHITE_LEVEL==0x000f0007,
              "static RAW sensor tags");
static_assert(ACAMERA_LENS_POSE_ROTATION==0x00080006 &&
              ACAMERA_LENS_POSE_TRANSLATION==0x00080007 &&
              ACAMERA_LENS_POSE_REFERENCE==0x0008000c &&
              ACAMERA_LENS_POSE_REFERENCE_PRIMARY_CAMERA==0 &&
              ACAMERA_LENS_POSE_REFERENCE_GYROSCOPE==1 &&
              ACAMERA_LENS_POSE_REFERENCE_UNDEFINED==2 &&
              ACAMERA_LENS_POSE_REFERENCE_AUTOMOTIVE==3, "lens pose tag and reference values");
static_assert(ACAMERA_LENS_FACING==0x00080005 && ACAMERA_SENSOR_ORIENTATION==0x000e000e &&
              ACAMERA_INFO_SUPPORTED_HARDWARE_LEVEL==0x00150000 &&
              ACAMERA_INFO_DEVICE_STATE_ORIENTATIONS==0x00150003);
static_assert(ACAMERA_SENSOR_INFO_EXPOSURE_TIME_RANGE==0x000f0003 &&
              ACAMERA_SENSOR_INFO_MAX_FRAME_DURATION==0x000f0004 &&
              ACAMERA_SENSOR_INFO_SENSITIVITY_RANGE==0x000f0001 &&
              ACAMERA_SENSOR_MAX_ANALOG_SENSITIVITY==0x000e000d);
static_assert(ACAMERA_SENSOR_INFO_ACTIVE_ARRAY_SIZE==0x000f0000 &&
              ACAMERA_SENSOR_INFO_PIXEL_ARRAY_SIZE==0x000f0006 &&
              ACAMERA_SENSOR_INFO_PRE_CORRECTION_ACTIVE_ARRAY_SIZE==0x000f000a);
static_assert(ACAMERA_SENSOR_INFO_TIMESTAMP_SOURCE==0x000f0008 &&
              ACAMERA_SENSOR_INFO_TIMESTAMP_SOURCE_UNKNOWN==0 &&
              ACAMERA_SENSOR_INFO_TIMESTAMP_SOURCE_REALTIME==1);
static_assert(ACAMERA_LENS_INTRINSIC_CALIBRATION==0x0008000a && ACAMERA_LENS_DISTORTION==0x0008000d);
static_assert(ACAMERA_LENS_FACING_FRONT==0 && ACAMERA_LENS_FACING_BACK==1 && ACAMERA_LENS_FACING_EXTERNAL==2);
static_assert(ACAMERA_INFO_SUPPORTED_HARDWARE_LEVEL_LIMITED==0 && ACAMERA_INFO_SUPPORTED_HARDWARE_LEVEL_FULL==1 &&
              ACAMERA_INFO_SUPPORTED_HARDWARE_LEVEL_LEGACY==2 && ACAMERA_INFO_SUPPORTED_HARDWARE_LEVEL_3==3 &&
              ACAMERA_INFO_SUPPORTED_HARDWARE_LEVEL_EXTERNAL==4);
static_assert(ACAMERA_SCALER_AVAILABLE_STREAM_CONFIGURATIONS_OUTPUT == 0 && ACAMERA_SCALER_AVAILABLE_STREAM_CONFIGURATIONS_INPUT == 1);
using Entry = ACameraMetadata_const_entry;
using Rational = ACameraMetadata_rational;
static_assert(offsetof(Entry, tag) == 0 && offsetof(Entry, type) == 4 && offsetof(Entry, count) == 8);
static_assert(offsetof(Entry, data) == (sizeof(void*) == 8 ? 16 : 12));
static_assert(sizeof(Entry) == (sizeof(void*) == 8 ? 24 : 16));
static_assert(std::is_same_v<decltype(Entry::tag),uint32_t>);
static_assert(std::is_same_v<decltype(Entry::type),uint8_t>);
static_assert(std::is_same_v<decltype(Entry::count),uint32_t>);
static_assert(std::is_same_v<decltype(Entry::data.u8),const uint8_t*>);
static_assert(std::is_same_v<decltype(Entry::data.i32),const int32_t*>);
static_assert(std::is_same_v<decltype(Entry::data.f),const float*>);
static_assert(std::is_same_v<decltype(Entry::data.i64),const int64_t*>);
static_assert(std::is_same_v<decltype(Entry::data.d),const double*>);
static_assert(std::is_same_v<decltype(Entry::data.r),const Rational*>);
static_assert(sizeof(Rational) == 8 && alignof(Rational) == alignof(int32_t));
static_assert(offsetof(Rational, denominator) == 4);
#define EXPECT(fn,sig) static_assert(std::is_same_v<decltype(&fn),sig>,#fn " prototype")
EXPECT(ACameraManager_create,ACameraManager*(*)());
EXPECT(ACameraManager_delete,void(*)(ACameraManager*));
EXPECT(ACameraManager_getCameraCharacteristics,camera_status_t(*)(ACameraManager*,const char*,ACameraMetadata**));
EXPECT(ACameraMetadata_getConstEntry,camera_status_t(*)(const ACameraMetadata*,uint32_t,Entry*));
EXPECT(ACameraMetadata_getAllTags,camera_status_t(*)(const ACameraMetadata*,int32_t*,const uint32_t**));
EXPECT(ACameraMetadata_copy,ACameraMetadata*(*)(const ACameraMetadata*));
EXPECT(ACameraMetadata_free,void(*)(ACameraMetadata*));
#if __ANDROID_API__ >= 29
EXPECT(ACameraMetadata_isLogicalMultiCamera,
       bool(*)(const ACameraMetadata*, size_t*, const char* const**));
using Extended = ACameraManager_ExtendedAvailabilityCallbacks;
EXPECT(ACameraManager_registerExtendedAvailabilityCallback,
       camera_status_t(*)(ACameraManager*, const Extended*));
EXPECT(ACameraManager_unregisterExtendedAvailabilityCallback,
       camera_status_t(*)(ACameraManager*, const Extended*));
static_assert(sizeof(Extended) == 10 * sizeof(void*));
static_assert(offsetof(Extended, availabilityCallbacks) == 0);
static_assert(offsetof(Extended, onCameraAccessPrioritiesChanged) == 3 * sizeof(void*));
static_assert(std::is_same_v<decltype(Extended::onCameraAccessPrioritiesChanged), void(*)(void*)>);
#if __ANDROID_API__ >= 30
static_assert(offsetof(Extended, onPhysicalCameraAvailable) == 4 * sizeof(void*));
static_assert(offsetof(Extended, onPhysicalCameraUnavailable) == 5 * sizeof(void*));
static_assert(offsetof(Extended, reserved) == 6 * sizeof(void*));
#endif
#endif
C
for triple in aarch64-linux-android24 armv7a-linux-androideabi24 i686-linux-android24 x86_64-linux-android24 aarch64-linux-android29 armv7a-linux-androideabi29 i686-linux-android29 x86_64-linux-android29 aarch64-linux-android30 armv7a-linux-androideabi30 i686-linux-android30 x86_64-linux-android30; do
 "$bin/$triple-clang++" -x c++ -std=c++17 -Wall -Werror -fsyntax-only "$src"
 printf 'Read-only camera metadata ABI matched: %s\n' "$triple"
done
