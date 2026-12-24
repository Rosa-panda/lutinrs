//! Read-only CameraManager concurrency preflight. Does not open either camera.
use super::super::{Env, Error, JValue};
use super::{calls::{method_id, object_no_args}, intent::new_key};
use core::{ffi::c_void, ptr::{self, addr_of, NonNull}};

const MAX_GROUPS: usize = 128;
const MAX_ID_BYTES: usize = 256;

/// Current public Android advertisement, not stream compatibility or a reservation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CameraPairAdvertisement {
    UnsupportedApi,
    ServiceUnavailable,
    AdvertisedTogether,
    NotAdvertisedTogether,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CameraPairQueryError {
    InvalidPair,
    TooManyGroups,
    Bridge(Error),
}

impl From<Error> for CameraPairQueryError {
    fn from(error: Error) -> Self { Self::Bridge(error) }
}

impl core::fmt::Display for CameraPairQueryError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidPair => f.write_str("expected two distinct nonempty camera identifiers"),
            Self::TooManyGroups => f.write_str("camera combination list exceeds the bridge limit"),
            Self::Bridge(error) => core::fmt::Display::fmt(error, f),
        }
    }
}

impl std::error::Error for CameraPairQueryError {}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_ID_BYTES && !id.chars().any(char::is_control)
}

impl Env<'_> {
    /// Check whether both app-selected cameras appear in the same advertised
    /// set on API 30+. Does not return other camera IDs or infer that either
    /// can currently be opened. Specific stream configurations still require
    /// a separate platform check.
    ///
    /// # Safety
    /// Context must be a live app-owned Context in the current JNI frame.
    pub unsafe fn camera_pair_advertisement(
        &self,
        context: NonNull<c_void>,
        first: &str,
        second: &str,
    ) -> Result<CameraPairAdvertisement, CameraPairQueryError> {
        use CameraPairAdvertisement as Status;
        if first == second || !valid_id(first) || !valid_id(second) {
            return Err(CameraPairQueryError::InvalidPair);
        }
        if self.android_api_level()? < 30 {
            return Ok(Status::UnsupportedApi);
        }

        let context_class = self.find_class(c"android/content/Context")?;
        let manager = self.find_class(c"android/hardware/camera2/CameraManager")?;
        let service = method_id(self, &context_class, c"getSystemService",
            c"(Ljava/lang/Class;)Ljava/lang/Object;", "Context camera service")?;
        let set = self.find_class(c"java/util/Set")?;
        let iterator = self.find_class(c"java/util/Iterator")?;
        let has_next = method_id(self, &iterator, c"hasNext", c"()Z", "camera combination iterator")?;
        let next = method_id(self, &iterator, c"next", c"()Ljava/lang/Object;", "camera combination row")?;
        let contains = method_id(self, &set, c"contains", c"(Ljava/lang/Object;)Z", "camera combination membership")?;
        let first = new_key(self, first)?;
        let second = new_key(self, second)?;

        let table = self.ready_table()?;
        let (call, boolean, delete) = unsafe {
            (
                addr_of!((*table).call_object_method_a).read(),
                addr_of!((*table).call_boolean_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let boolean = boolean.ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let args = [JValue { object: manager.0.ptr.as_ptr() }];
        let service = match self.owned_ref(
            unsafe { call(self.ptr.as_ptr(), context.as_ptr(), service.as_ptr(), args.as_ptr()) },
            delete, "camera service",
        ) {
            Ok(service) => service,
            Err(Error::NullResult(_)) => return Ok(Status::ServiceUnavailable),
            Err(error) => return Err(error.into()),
        };

        let combos = unsafe {
            object_no_args(self, service.ptr, &manager, c"getConcurrentCameraIds",
                c"()Ljava/util/Set;", "CameraManager.getConcurrentCameraIds")?
        };
        let rows = unsafe {
            object_no_args(self, combos.ptr, &set, c"iterator",
                c"()Ljava/util/Iterator;", "camera combination rows")?
        };
        for index in 0..=MAX_GROUPS {
            let more = unsafe { boolean(self.ptr.as_ptr(), rows.ptr.as_ptr(), has_next.as_ptr(), ptr::null()) };
            if self.exception_pending()? {
                return Err(Error::PendingException.into());
            }
            if more == 0 {
                return Ok(Status::NotAdvertisedTogether);
            }
            if index == MAX_GROUPS {
                return Err(CameraPairQueryError::TooManyGroups);
            }
            let group = self.owned_ref(
                unsafe { call(self.ptr.as_ptr(), rows.ptr.as_ptr(), next.as_ptr(), ptr::null()) },
                delete, "camera combination set",
            )?;
            // Both inputs must be found in this same row; never combine
            // membership across sets or enumerate unrelated device IDs.
            let mut matched = true;
            for id in [&first, &second] {
                let args = [JValue { object: id.ptr.as_ptr() }];
                let found = unsafe { boolean(self.ptr.as_ptr(), group.ptr.as_ptr(), contains.as_ptr(), args.as_ptr()) };
                if self.exception_pending()? {
                    return Err(Error::PendingException.into());
                }
                if found == 0 {
                    matched = false;
                    break;
                }
            }
            if matched {
                return Ok(Status::AdvertisedTogether);
            }
        }
        unreachable!("bounded camera group iteration always returns")
    }
}
