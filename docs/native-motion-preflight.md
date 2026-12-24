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

## Register an exact motion variant

`MotionSensorQueue::enable_with_selection` lets an app select the
matching wake or non-wake sensor. A missing variant never falls back.
Explicit variants require the API 29+ public sensor identity getter
so events are filtered by the exact handle and boot-time epoch. The
legacy default is unchanged. Only one variant of each motion type can
be active at a time; retiming and unregistering use the exact registered
pointer. No hardware wake behavior is promised.

API 35 tests restart on the explicit non-wake virtual accelerometer,
rejecting duplicate registration, retiming the same sensor and
receiving fresh samples. If the virtual device lacks a wake-up
variant the test ensures that selecting it does not fall back.

Queue metadata follows the registered sensor while enabled. After
disable, `properties` and `capabilities` return to the platform default.
Use queue-free preflight for a prospective selection. The host selector
test distinguishes different synthetic active/default metadata, while
API 35 checks exact preflight agreement during the virtual non-wake
registration and default fallback after disable. No physical device
with dual wake-class variants was tested.


### Changed mouse or stylus button on a borrowed app event

`MotionEvent::button_edge` reads the one changed button for an app-supplied
button press or release. It returns the action button separately from the
platform's complete held-buttons mask after the event. It never calls the
[NDK action-button getter](https://developer.android.com/ndk/reference/group/input#amotionevent_getactionbutton)
on move, scroll, or any other non-button action where the value is undefined.
This is opt-in, API 33+ via native symbol resolution; an unavailable symbol
is distinct from zero or multiple changed bits. Known and future one-bit
values survive unchanged. There is no input dispatch, injection, or
system-wide listening here.
