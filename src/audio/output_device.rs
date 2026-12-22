use core::num::NonZeroI32;

/// Opaque currently valid Android audio-device identifier. Obtain it from
/// an app-owned platform selection, not a device category or saved address.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OutputDeviceId(NonZeroI32);

impl OutputDeviceId {
    pub const fn from_android_id(id: i32) -> Option<Self> {
        if id > 0 {
            match NonZeroI32::new(id) {
                Some(id) => Some(Self(id)),
                None => None,
            }
        } else {
            None
        }
    }

    pub const fn android_id(self) -> i32 {
        self.0.get()
    }
}

/// Readback of this stream's reported output choice, not a policy override
/// or evidence about where individual audio samples were played.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OutputDeviceStatus {
    SystemSelected(Option<OutputDeviceId>),
    Confirmed(OutputDeviceId),
    Unconfirmed {
        requested: OutputDeviceId,
        reported: Option<OutputDeviceId>,
    },
}

#[cfg(any(target_os = "android", test))]
pub(super) fn classify_device(
    requested: Option<OutputDeviceId>,
    raw: i32,
) -> Result<OutputDeviceStatus, ()> {
    if raw < 0 {
        return Err(());
    }
    let reported = OutputDeviceId::from_android_id(raw);
    Ok(match requested {
        None => OutputDeviceStatus::SystemSelected(reported),
        Some(requested) if Some(requested) == reported => OutputDeviceStatus::Confirmed(requested),
        Some(requested) => OutputDeviceStatus::Unconfirmed {
            requested,
            reported,
        },
    })
}

#[cfg(test)]
#[test]
fn matching_requires_the_identical_positive_android_id() {
    let own = OutputDeviceId::from_android_id(7).unwrap();
    let other = OutputDeviceId::from_android_id(8).unwrap();
    assert!(OutputDeviceId::from_android_id(-1).is_none());
    assert_eq!(
        classify_device(None, 0),
        Ok(OutputDeviceStatus::SystemSelected(None))
    );
    assert_eq!(
        classify_device(Some(own), 7),
        Ok(OutputDeviceStatus::Confirmed(own))
    );
    assert_eq!(
        classify_device(Some(own), 8),
        Ok(OutputDeviceStatus::Unconfirmed {
            requested: own,
            reported: Some(other),
        })
    );
    assert_eq!(
        classify_device(Some(own), 0),
        Ok(OutputDeviceStatus::Unconfirmed {
            requested: own,
            reported: None,
        })
    );
    assert_eq!(classify_device(Some(own), -1), Err(()));
}
