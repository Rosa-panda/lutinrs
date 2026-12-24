//! Read Android's static telecom declarations, never live call or SIM state.
use super::super::{Env, Error, JValue, OwnedRef};
use super::{
    calls::{method_id, object_no_args},
    intent::new_key,
};
use core::{
    ffi::c_void,
    ptr::{addr_of, NonNull},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TelecomFeatureState {
    /// This feature name was not public on the current Android API level.
    NotDefinedOnApi,
    NotAdvertised,
    Advertised,
}

/// Static PackageManager declarations. None of these fields imply
/// service availability, network registration, permission or call capability
/// for the calling application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceTelecomFeatures {
    pub telecom_api: TelecomFeatureState,
    pub telephony_calling_api: TelecomFeatureState,
    pub telephony_radio: bool,
}

impl Env<'_> {
    /// Read fixed public device-feature flags, without looking up a
    /// subscription, opening a service, requesting permission, or dialing.
    ///
    /// # Safety
    /// `context` is this app user's live Context reference, from this JNI
    /// frame and VM. No foreign package or user Context may be supplied.
    pub unsafe fn device_telecom_features(
        &self,
        context: NonNull<c_void>,
    ) -> Result<DeviceTelecomFeatures, Error> {
        let class = self.find_class(c"android/content/Context")?;
        if !unsafe { class.is_instance(context) }? {
            return Err(Error::UnexpectedJavaType("Context"));
        }
        let sdk = self.android_api_level()?;
        // SAFETY: this receiver was checked against Context and the exact
        // return descriptor identifies the public PackageManager object.
        let manager = unsafe {
            object_no_args(
                self,
                context,
                &class,
                c"getPackageManager",
                c"()Landroid/content/pm/PackageManager;",
                "Context.getPackageManager",
            )?
        };
        let manager_class = self.find_class(c"android/content/pm/PackageManager")?;
        if !unsafe { manager_class.is_instance(manager.ptr) }? {
            return Err(Error::UnexpectedJavaType("PackageManager"));
        }
        let id = method_id(
            self,
            &manager_class,
            c"hasSystemFeature",
            c"(Ljava/lang/String;)Z",
            "PackageManager.hasSystemFeature",
        )?;
        let table = self.ready_table()?;
        let call = unsafe { addr_of!((*table).call_boolean_method_a).read() }
            .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let has = |name| -> Result<bool, Error> {
            let key: OwnedRef<'_, '_> = new_key(self, name)?;
            let argument = JValue {
                object: key.ptr.as_ptr(),
            };
            // SAFETY: live PM, exact boolean method, and one live JNI String.
            let value = unsafe {
                call(
                    self.ptr.as_ptr(),
                    manager.ptr.as_ptr(),
                    id.as_ptr(),
                    &argument,
                )
            };
            if self.exception_pending()? {
                Err(Error::PendingException)
            } else {
                Ok(value != 0)
            }
        };
        let feature = |name| -> Result<TelecomFeatureState, Error> {
            if sdk < 33 {
                Ok(TelecomFeatureState::NotDefinedOnApi)
            } else if has(name)? {
                Ok(TelecomFeatureState::Advertised)
            } else {
                Ok(TelecomFeatureState::NotAdvertised)
            }
        };
        Ok(DeviceTelecomFeatures {
            telecom_api: feature("android.software.telecom")?,
            telephony_calling_api: feature("android.hardware.telephony.calling")?,
            telephony_radio: has("android.hardware.telephony")?,
        })
    }
}
