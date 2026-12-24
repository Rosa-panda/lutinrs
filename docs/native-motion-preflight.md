# Native motion sensor preflight

`AppMotionSensors::preflight` borrows one native default accelerometer
or gyroscope internally and returns only scalar metadata. Platform
default selection matches the existing queue. An explicit wake-up
class uses `ASensorManager_getDefaultSensorEx` and returns None if that
variant is absent, without silently trying another one. This does not
change the separate queue's selection, open a Looper or event queue,
create a direct channel, enable sampling, or retain a sensor pointer.

FIFO reservations, minimum period, resolution, reporting mode, wake
classification and direct-channel properties describe advertised
capabilities only. They do not imply permission, actual wake behavior,
or successful sampling. The API 35 fixture compares all three selection
modes per motion type with the public SDK and checks the absent cases.
No vendor names, handles, sensor data, or hardware measurements are used.

Sources: [Android NDK sensor reference](https://developer.android.com/ndk/reference/group/sensor)
and [AOSP sensor wrapper](https://android.googlesource.com/platform/frameworks/base/+/master/native/android/sensor.cpp).
