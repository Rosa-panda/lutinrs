//! User-mediated system dialer handoff. This module never places a call.
use super::super::{Env, Error, JValue, OwnedRef};
use super::{
    calls::{copy_string, method_id, object_no_args},
    intent::new_key,
    MainThread,
};
use core::{
    ffi::c_void,
    ptr::{self, addr_of, NonNull},
};

/// Plain app-supplied digits, optionally preceded by + for an international
/// number. This type does not resolve contacts or validate subscription
/// details. No URI, service code, extension, pause or control sequence.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DialNumber<'number>(&'number str);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidDialNumber;
impl core::fmt::Display for InvalidDialNumber {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("expected plain ASCII dialing digits")
    }
}
impl std::error::Error for InvalidDialNumber {}
impl core::fmt::Debug for DialNumber<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("DialNumber").finish_non_exhaustive()
    }
}
impl<'number> DialNumber<'number> {
    pub fn new(number: &'number str) -> Result<Self, InvalidDialNumber> {
        let (digits, valid_length) = if let Some(digits) = number.strip_prefix('+') {
            (digits, digits.len() <= 15 && !digits.starts_with('0'))
        } else {
            (number, number.len() <= 20)
        };
        if valid_length && !digits.is_empty() && digits.bytes().all(|n| n.is_ascii_digit()) {
            Ok(Self(number))
        } else {
            Err(InvalidDialNumber)
        }
    }
}

const ACTION: &str = "android.intent.action.DIAL";
const SCHEME: &str = "tel";

fn phone_uri<'env, 'thread>(
    env: &'env Env<'thread>,
    number: DialNumber<'_>,
) -> Result<OwnedRef<'env, 'thread>, Error> {
    let scheme = new_key(env, SCHEME)?;
    let digits = new_key(env, number.0)?;
    let class = env.find_class(c"android/net/Uri")?;
    let table = env.ready_table()?;
    let (get, call, delete) = unsafe {
        (
            addr_of!((*table).get_static_method_id).read(),
            addr_of!((*table).call_static_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let get = get.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
    let call = call.ok_or(Error::MissingFunction("CallStaticObjectMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    let method = env.checked_pointer(
        unsafe {
            get(
                env.ptr.as_ptr(),
                class.0.ptr.as_ptr(),
                c"fromParts".as_ptr(),
                c"(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Landroid/net/Uri;"
                    .as_ptr(),
            )
        },
        "dial Uri.fromParts",
    )?;
    let args = [
        JValue {
            object: scheme.ptr.as_ptr(),
        },
        JValue {
            object: digits.ptr.as_ptr(),
        },
        JValue {
            object: ptr::null_mut(),
        },
    ];
    // SAFETY: exact framework method and live String/String/null arguments.
    env.owned_ref(
        unsafe {
            call(
                env.ptr.as_ptr(),
                class.0.ptr.as_ptr(),
                method.as_ptr(),
                args.as_ptr(),
            )
        },
        delete,
        "dial Uri.fromParts",
    )
}

/// Frame-local, read-only system dialer request. Preparation does not
/// resolve a handler, launch an Activity, call a number or send any data.
pub struct PreparedSystemDialer<'env, 'thread>(OwnedRef<'env, 'thread>);

impl<'thread> Env<'thread> {
    pub fn prepare_system_dialer(
        &self,
        number: Option<DialNumber<'_>>,
    ) -> Result<PreparedSystemDialer<'_, 'thread>, Error> {
        let class = self.find_class(c"android/content/Intent")?;
        let action = new_key(self, ACTION)?;
        let uri = number.map(|number| phone_uri(self, number)).transpose()?;
        let signature = if uri.is_some() {
            c"(Ljava/lang/String;Landroid/net/Uri;)V"
        } else {
            c"(Ljava/lang/String;)V"
        };
        let ctor = method_id(
            self,
            &class,
            c"<init>",
            signature,
            "dial Intent constructor",
        )?;
        let table = self.ready_table()?;
        let (new, delete) = unsafe {
            (
                addr_of!((*table).new_object_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let new = new.ok_or(Error::MissingFunction("NewObjectA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let args = [
            JValue {
                object: action.ptr.as_ptr(),
            },
            JValue {
                object: uri.as_ref().map_or(ptr::null_mut(), |uri| uri.ptr.as_ptr()),
            },
        ];
        // SAFETY: constructor signature determines whether it reads one
        // or two arguments; both temporary JNI references stay live.
        self.owned_ref(
            unsafe {
                new(
                    self.ptr.as_ptr(),
                    class.0.ptr.as_ptr(),
                    ctor.as_ptr(),
                    args.as_ptr(),
                )
            },
            delete,
            "dial Intent constructor",
        )
        .map(PreparedSystemDialer)
    }
}

impl PreparedSystemDialer<'_, '_> {
    /// Verify the exact action and optional supplied prefill without
    /// exposing the reference or returning a phone number.
    pub fn matches(&self, expected: Option<DialNumber<'_>>) -> Result<bool, Error> {
        let env = self.0.env;
        let intent = env.find_class(c"android/content/Intent")?;
        let action = unsafe {
            object_no_args(
                env,
                self.0.ptr,
                &intent,
                c"getAction",
                c"()Ljava/lang/String;",
                "dial Intent.getAction",
            )
        }?;
        if copy_string(action)? != ACTION {
            return Ok(false);
        }
        let get = method_id(
            env,
            &intent,
            c"getData",
            c"()Landroid/net/Uri;",
            "dial Intent.getData",
        )?;
        let table = env.ready_table()?;
        let (call, delete) = unsafe {
            (
                addr_of!((*table).call_object_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let raw_data = unsafe {
            call(
                env.ptr.as_ptr(),
                self.0.ptr.as_ptr(),
                get.as_ptr(),
                ptr::null(),
            )
        };
        if raw_data.is_null() {
            return if env.exception_pending()? {
                Err(Error::PendingException)
            } else {
                Ok(expected.is_none())
            };
        }
        let data = env.owned_ref(raw_data, delete, "dial Intent.getData")?;
        let Some(expected) = expected else {
            return Ok(false);
        };
        let uri = env.find_class(c"android/net/Uri")?;
        let scheme = unsafe {
            object_no_args(
                env,
                data.ptr,
                &uri,
                c"getScheme",
                c"()Ljava/lang/String;",
                "dial Uri.getScheme",
            )
        }?;
        if copy_string(scheme)? != SCHEME {
            return Ok(false);
        }
        let digits = unsafe {
            object_no_args(
                env,
                data.ptr,
                &uri,
                c"getSchemeSpecificPart",
                c"()Ljava/lang/String;",
                "dial Uri.getSchemeSpecificPart",
            )
        }?;
        Ok(copy_string(digits)? == expected.0)
    }
}

impl MainThread<'_, '_> {
    /// Hand off an explicit app-user Dial action to Android's dialer.
    /// Android selects a handler; this does not place a call or request
    /// CALL_PHONE. Java launch exceptions are preserved for the app.
    ///
    /// # Safety
    /// `activity` is an app-owned live foreground Activity in this JNI
    /// frame. Call only for a current, deliberate user Dial action.
    pub unsafe fn show_system_dialer(
        &self,
        activity: NonNull<c_void>,
        number: Option<DialNumber<'_>>,
    ) -> Result<(), Error> {
        let env = self.env();
        let class = env.find_class(c"android/app/Activity")?;
        if !unsafe { class.is_instance(activity)? } {
            return Err(Error::InvalidComponentName);
        }
        let intent = env.prepare_system_dialer(number)?;
        let method = method_id(
            env,
            &class,
            c"startActivity",
            c"(Landroid/content/Intent;)V",
            "dial Activity.startActivity",
        )?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let args = [JValue {
            object: intent.0.ptr.as_ptr(),
        }];
        // SAFETY: live foreground Activity; only the exact ACTION_DIAL
        // request can be passed to this launch method.
        unsafe {
            call(
                env.ptr.as_ptr(),
                activity.as_ptr(),
                method.as_ptr(),
                args.as_ptr(),
            )
        };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_plain_digits_and_rejects_service_or_uri_syntax() {
        for value in ["0", "00123", "+12025550123", "+123456789012345"] {
            assert!(DialNumber::new(value).is_ok());
        }
        for value in [
            "",
            "+",
            "+012",
            "+1234567890123456",
            "123456789012345678901",
            "*#06#",
            "tel:12",
            "１",
            "12,3",
            "12;3",
            "12\0",
            "1 2",
            "1%23",
        ] {
            assert_eq!(DialNumber::new(value), Err(InvalidDialNumber));
        }
        assert!(!format!("{:?}", DialNumber::new("123").unwrap()).contains("123"));
    }
}
