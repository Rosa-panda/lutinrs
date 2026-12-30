use std::{
    fmt,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

// Convert a pre-epoch duration to the containing wall-clock second.
// Floating point ceil can lose a fractional nanosecond long before
// reaching the i64 limit. Retain the previous saturating magnitude.
fn before_epoch_seconds(duration: Duration) -> i64 {
    let whole = i64::try_from(duration.as_secs()).unwrap_or(i64::MAX);
    -whole.saturating_add(i64::from(duration.subsec_nanos() != 0))
}

/// A moment on the wall clock in the user's time zone, which std cannot give.
/// For names and labels; measure durations with `Instant`.
/// ```
/// use lutin_android_bridge::native::LocalTime;
/// let now = LocalTime::now();
/// println!("{now}");                                  // 2026-12-28 18:05:09
/// println!("{:02}:{:02}", now.hour, now.minute);      // 18:05
/// let saved = LocalTime::at(std::time::UNIX_EPOCH);   // e.g. a file's modified time
/// assert!(saved < now);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct LocalTime {
    pub year: i32,
    /// 1..=12
    pub month: u8,
    /// 1..=31
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    /// Seconds the zone is ahead of UTC at this moment, to turn a date the user
    /// typed back into Unix time.
    pub offset: i32,
}
impl LocalTime {
    pub fn now() -> Self {
        Self::at(SystemTime::now())
    }
    /// The zone's rules at that moment apply, including daylight saving.
    /// Hosts other than Linux and Android answer in UTC.
    pub fn at(time: SystemTime) -> Self {
        let seconds = match time.duration_since(UNIX_EPOCH) {
            Ok(after) => after.as_secs() as i64,
            Err(before) => before_epoch_seconds(before.duration()),
        };
        Self::zoned(seconds).unwrap_or_else(|| Self::utc(seconds))
    }
    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn zoned(seconds: i64) -> Option<Self> {
        use core::ffi::{c_int, c_long};
        unsafe extern "C" {
            fn tzset();
            fn localtime_r(time: *const c_long, out: *mut [c_long; 16]) -> *mut c_int;
        }
        let time = c_long::try_from(seconds).ok()?;
        // Larger and at least as aligned as any `struct tm`.
        let mut tm = [0 as c_long; 16];
        // SAFETY: valid pointers for the call; the first nine fields are ints,
        // and a long with the offset comes right after them.
        let fields = unsafe {
            tzset();
            let out = localtime_r(&time, &mut tm);
            if out.is_null() {
                return None;
            }
            std::ptr::read(tm.as_ptr().cast::<[c_int; 9]>())
        };
        let [second, minute, hour, day, month, year, ..] = fields;
        Some(Self {
            year: year + 1900,
            month: month as u8 + 1,
            day: day as u8,
            hour: hour as u8,
            minute: minute as u8,
            second: second as u8,
            offset: tm[(9 * size_of::<c_int>()).div_ceil(size_of::<c_long>())] as i32,
        })
    }
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    fn zoned(_: i64) -> Option<Self> {
        None
    }
    // Gregorian date from a day count, in 400-year eras starting in March.
    fn utc(seconds: i64) -> Self {
        let clock = seconds.rem_euclid(86400);
        let days = seconds.div_euclid(86400) + 719_468;
        let (era, day) = (days.div_euclid(146_097), days.rem_euclid(146_097));
        let year = (day - day / 1460 + day / 36524 - day / 146_096) / 365;
        let day = day - (365 * year + year / 4 - year / 100);
        let month = (5 * day + 2) / 153;
        Self {
            year: (year + era * 400 + i64::from(month >= 10)) as i32,
            month: (if month < 10 { month + 3 } else { month - 9 }) as u8,
            day: (day - (153 * month + 2) / 5 + 1) as u8,
            hour: (clock / 3600) as u8,
            minute: (clock / 60 % 60) as u8,
            second: (clock % 60) as u8,
            offset: 0,
        }
    }
}
impl fmt::Display for LocalTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calendar_dates_without_a_zone() {
        for (seconds, text) in [
            (0, "1970-01-01 00:00:00"),
            (-1, "1969-12-31 23:59:59"),
            (951_782_400, "2000-02-29 00:00:00"),
            (1_798_484_709, "2026-12-28 19:05:09"),
        ] {
            assert_eq!(LocalTime::utc(seconds).to_string(), text);
        }
    }
}

#[cfg(test)]
#[test]
fn pre_epoch_seconds_floor_exact_fraction_without_float_rounding() {
    for (duration, expected) in [
        (Duration::ZERO, 0),
        (Duration::from_nanos(1), -1),
        (Duration::from_nanos(999_999_999), -1),
        (Duration::from_secs(1), -1),
        (Duration::new(1, 1), -2),
        (Duration::from_secs(31_536_000), -31_536_000),
        (Duration::new(31_536_000, 1), -31_536_001),
        (Duration::new(31_536_000, 999_999_999), -31_536_001),
        (Duration::new(1_000_000_000, 1), -1_000_000_001),
        (Duration::new(i64::MAX as u64 - 1, 1), -i64::MAX),
        (Duration::new(i64::MAX as u64, 0), -i64::MAX),
        (Duration::new(i64::MAX as u64, 1), -i64::MAX),
        (Duration::MAX, -i64::MAX),
    ] {
        assert_eq!(before_epoch_seconds(duration), expected);
    }
    // A real calendar boundary affected by nanoseconds lost in the old
    // rounded f64 path. Use UTC conversion only (host zone is irrelevant).
    let duration = Duration::new(31_536_000, 1);
    assert_eq!(-(duration.as_secs_f64().ceil() as i64), -31_536_000);
    assert_eq!(LocalTime::utc(before_epoch_seconds(duration)).to_string(),
        "1968-12-31 23:59:59");
}
