//! Narrow Android framework operations. Calls that resolve Android platform
//! classes require Android; building the API on a host does not execute them.

#[cfg(any(target_os = "android", all(test, unix)))]
#[path = "asset_region.rs"]
mod asset_region;
#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
#[path = "positioned_io.rs"]
mod positioned_io;
#[cfg(any(target_os = "android", test))]
#[path = "assets.rs"]
mod assets;
#[cfg(target_os = "android")]
pub use assets::{Asset, AppAssetBuffer, AssetDir, AssetManager, AssetMode, NativeAssets};
#[cfg(target_os = "android")]
#[allow(deprecated)]
pub use assets::AppAsset;
#[cfg(target_os = "android")]
#[allow(deprecated)]
pub use assets::AppAssetDir;
#[cfg(target_os = "android")]
#[allow(deprecated)]
pub use assets::AppAssets;
#[cfg(target_os = "android")]
pub use asset_region::AssetRegion;
#[cfg(target_os = "android")]
pub use asset_region::AssetReadMapping;
#[cfg(target_os = "android")]
#[path = "native_configuration.rs"]
mod native_configuration;
#[cfg(target_os = "android")]
pub use native_configuration::{
    ConfigurationChanges, Configuration, NativeConfigurationTracker, NativeLayoutMetrics,
    ResourceDensity, ResourceLayoutDirection, ResourceNightMode, ResourceOrientation,
};
#[cfg(target_os = "android")]
#[allow(deprecated)]
pub use native_configuration::NativeConfiguration;
#[path = "app_info.rs"]
mod app_info;
#[path = "android_calls.rs"]
mod calls;
#[path = "jni_fields.rs"]
mod jni_fields;
#[path = "components.rs"]
mod components;
mod private_service;
pub use private_service::PrivateServiceResolution;
mod private_service_session;
pub use private_service_session::{PrivateServiceSession, PrivateServiceSessionError};
#[cfg(target_os = "android")]
mod private_service_ndk_binder;
#[cfg(target_os = "android")]
pub use private_service_ndk_binder::{PrivateNdkBinderError, ScopedLocalServiceBinder};
pub use app_info::AppInfo;
pub use components::{AppActivityResultCode, Intent, ReceivedActivityResult};
#[allow(deprecated)]
pub use components::AppIntent;
#[path = "intent.rs"]
pub(crate) mod intent;
#[path = "incoming_share.rs"]
mod incoming_share;
pub use incoming_share::{IncomingImageClipResult, IncomingImageShare, IncomingImageShareResult, IncomingImageShares, IncomingImageSharesResult};
#[path = "permissions.rs"]
mod permissions;
#[cfg(feature = "ui")]
pub(crate) use permissions::permission_name;
pub use permissions::{
    PendingPermissionRequest, PermissionDecision, PermissionRequestMatch, PermissionResult,
    PermissionState, PlatformPermissionResult, VisualMediaPermissions,
};
#[path = "preferences.rs"]
mod preferences;
mod preference_callbacks;
pub use preference_callbacks::{AppPreferenceChange, AppPreferenceListenerError, AppPreferenceSubscription};
pub use preferences::{PreferenceStringRead, SharedPreferences, SharedPreferencesEditor};
#[allow(deprecated)]
pub use preferences::{AppPreferenceEditor, AppPreferences};
#[path = "app_theme.rs"]
mod app_theme;
pub use app_theme::AppNightPreference;
#[path = "app_locale.rs"]
mod app_locale;
#[path = "configuration.rs"]
mod configuration;
pub use configuration::{LayoutDirection, NightMode, Orientation, ResourceConfiguration};
#[path = "main_thread.rs"]
mod main_thread;
pub use main_thread::{ActivityWindowReader, ActivityWindowSnapshot, MainThread, RequestedOrientation};
#[path = "clock.rs"]
mod clock;
pub use clock::AndroidClockSnapshot;
#[path = "app_process_exit.rs"]
mod app_process_exit;
pub use app_process_exit::{ApplicationExitInfo, AppProcessExitError, AppProcessExitQuery, AppProcessExitReason, AppProcessExitStatus};
#[allow(deprecated)]
pub use app_process_exit::AppProcessExit;

#[path = "memory.rs"]
mod memory;
pub use memory::MemoryInfo;
#[allow(deprecated)]
pub use memory::AppMemoryInfo;
mod memory_callbacks;
mod audio_output_inventory;
mod audio_output_hints;
pub use audio_output_hints::AppAudioOutputHints;
pub use audio_output_inventory::{
    AppAudioOutputClose, AppAudioOutputRegistration, AppAudioOutputSubscription, AudioOutputType,
    AudioOutputProfile, AudioOutputProfiles, AudioProfileAssessment, AudioProfileChannels, AudioProfileRequest,
};
pub use memory_callbacks::{AppTrimClose, AppTrimRegistration, AppTrimSignal, AppTrimSubscription};
#[path = "connectivity.rs"]
mod connectivity;
mod connectivity_events;
#[cfg(target_os = "android")]
mod network_socket;
#[cfg(target_os = "android")]
pub use network_socket::AppSocketNetwork;
pub use connectivity_events::{DefaultNetworkAccess, DefaultNetworkSnapshot, DefaultNetworkTracker};
pub use connectivity::{
    AppDefaultNetworkLinkMtu, AppLinkMtu, AppLinkMtuError, ConnectivityState, DefaultNetworkClose,
    DefaultNetworkRegistration, DefaultNetworkSubscription,
    InternetTransport, NetworkAvailability,
};
#[path = "background_policy.rs"]
mod background_policy;
pub use background_policy::{AppBackgroundPolicy, StandbyBucket};
#[allow(deprecated)]
pub use background_policy::AppStandbyBucket;
#[path = "battery.rs"]
mod battery;
pub use battery::{AppBatteryChargeStatus, AppBatteryLevel, AppBatterySnapshot};
#[path = "direct_boot.rs"]
mod direct_boot;
pub use direct_boot::{AppDirectBootState, DeviceProtectedAppContext, DeviceProtectedContextError};
#[path = "job_pending_reason.rs"]
mod job_pending_reason;
pub use job_pending_reason::AppJobPendingReason;
#[path = "haptic_support.rs"]
mod haptic_support;
pub use haptic_support::{HapticEffectSupport, HapticSupportError, PredefinedHapticEffect, PredefinedHapticPrimitive, ViewHapticFeedback, ViewHapticOutcome};
#[path = "power.rs"]
mod power;
pub use power::{AppPowerInfo, ThermalStatus};
#[path = "display.rs"]
mod display;
pub use display::{AppDisplayInfo, DisplayMode, AppDisplayModesError, DisplayRotation};
#[allow(deprecated)]
pub use display::AppDisplayMode;
#[path = "metrics.rs"]
mod metrics;
pub use metrics::ResourceMetrics;
#[path = "clipboard.rs"]
mod clipboard;
pub use clipboard::{ClipboardImageOffer, ClipboardImagePaste};
#[cfg(feature = "telecom")]
#[path = "voip_handshake.rs"]
mod voip_handshake;
#[cfg(feature = "telecom")]
pub use voip_handshake::{VoipDisconnectCause, VoipHandshake, VoipHandshakeError};
#[cfg(all(feature = "telecom", target_os = "android"))]
pub use voip_handshake::{VoipAckBudget, VoipAckBudgetError};
#[cfg(feature = "telecom")]
#[path = "voip_control.rs"]
mod voip_control;
#[cfg(feature = "telecom")]
pub use voip_control::{
    AppVoipCallId, AppVoipControl, AppVoipOutcome, AppVoipRouteOutcome, VoipControlError, VoipFailureCode,
    VoipFailureDisposition, VoipFailureReport, VoipRouteOutcomeStatus,
};
#[cfg(feature = "telecom")]
#[path = "voip_admission.rs"]
mod voip_admission;
#[cfg(feature = "telecom")]
pub use voip_admission::AppVoipAdmission;
#[cfg(feature = "telecom")]
#[path = "voip_mute.rs"]
mod voip_mute;
#[cfg(feature = "telecom")]
pub use voip_mute::{AppVoipMuteObserver, VoipMuteObservation};
#[cfg(feature = "telecom")]
#[path = "voip_binding.rs"]
mod voip_binding;
#[cfg(feature = "telecom")]
pub use voip_binding::{VoipBindingReadiness, VoipBindingCheckError};
#[cfg(feature = "telecom")]
#[path = "voip_routes.rs"]
mod voip_routes;
#[cfg(feature = "telecom")]
pub use voip_routes::{RetainedVoipEndpoint, VoipRouteCatalog, VoipRouteChoice, VoipRouteError};
#[cfg(feature = "telecom")]
#[path = "voip_account.rs"]
mod voip_account;
#[cfg(feature = "telecom")]
pub use voip_account::{
    PreparedVoipAccount, PreparedVoipCallAttributes, VoipAccountError, VoipAttributeSummary,
    VoipEndpointChoice, VoipEndpointKind, VoipEndpointList,
};
#[cfg(feature = "audio")]
#[path = "communication_audio.rs"]
mod communication_audio;
#[cfg(feature = "audio")]
#[cfg(target_os = "android")]
mod voice_effects;
#[cfg(feature = "audio")]
#[cfg(target_os = "android")]
pub use voice_effects::{ProcessedVoiceInput, VoiceEffect, VoiceEffectStatus};
#[path = "app_back.rs"]
mod app_back;
pub use app_back::{AppBackError, AppBackRegistration};
mod app_back_event;
pub use app_back_event::{AppBackEventError, AppBackEventReader, BackEvent, BackSwipeEdge};
#[allow(deprecated)]
pub use app_back_event::AppBackEventSnapshot;

#[cfg(feature = "audio")]
#[path = "app_audio_focus.rs"]
mod app_audio_focus;
#[cfg(feature = "audio")]
pub use app_audio_focus::{
    AudioFocusRequest, AppFocusCallbackToken, AppFocusContent, AppFocusError, AppFocusGain,
    AppFocusOptions, AppFocusState, AppFocusUsage,
};
#[cfg(feature = "audio")]
#[allow(deprecated)]
pub use app_audio_focus::AppAudioFocusRequest;
#[path = "dialer.rs"]
mod dialer;
pub use dialer::{
    DialNumber, IncomingDialIntent, InvalidDialNumber, PreparedSystemDialer, ReceivedDialNumber,
};
mod dialer_role;
pub use dialer_role::AppDialerRoleState;
mod telecom_features;
#[path = "camera_concurrency.rs"]
mod camera_concurrency;
#[path = "camera_concurrent_streams.rs"]
mod camera_concurrent_streams;
pub use camera_concurrent_streams::{
    ConcurrentOutputRequest, ConcurrentStreamCatalog, ConcurrentStreamCatalogQuery,
    ConcurrentStreamQueryError, ConcurrentStreamRow, ConcurrentStreamSize, ConcurrentStreamSlot,
};
pub use camera_concurrency::{CameraPairAdvertisement, CameraPairQueryError};
pub use telecom_features::{DeviceTelecomFeatures, TelecomFeatureState};
#[path = "documents.rs"]
mod documents;
#[cfg(feature = "ui")]
pub(crate) use documents::{valid_create_document_mime, valid_document_name};
mod document_tree;
mod document_tree_children;
#[cfg(target_os = "android")]
pub use document_tree_children::{DocumentTreeQueryCancellation, DocumentTreeQueryCancelRequest};
pub use document_tree_children::{DocumentTreeChild, DocumentTreeChildren, DocumentTreeChildrenError, DocumentTreeChildrenLimits, ListedDocumentTreeFile};
pub use document_tree::{DocumentTreeSelection, SelectedDocumentTree};
#[cfg(unix)]
mod file_range_export;
#[cfg(feature = "audio")]
pub use communication_audio::{
    AudioSessionState, CommunicationAudioSession, CommunicationRoute, CommunicationRouteConfirmation,
    CommunicationRouteKind, CommunicationRouteObservation, CommunicationRouteStatus,
    FocusCallbackToken, FocusChange, FocusDecision, RouteCallbackToken,
};
#[path = "handler.rs"]
mod handler;
pub use handler::{Handler, RetainedMainHandler};
#[allow(deprecated)]
pub use handler::AppMainHandler;
#[path = "frame.rs"]
mod frame;
#[path = "notifications.rs"]
mod notifications;
#[path = "resources.rs"]
pub(crate) mod resources;
#[cfg(unix)]
pub use documents::{CreatedDocumentWriteError, CreatedDocumentRangeError, DocumentFileExportRange};
#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
pub use documents::{DocumentSliceError, SelectedDocumentSlice};
#[cfg(target_os = "android")]
pub use documents::{DocumentImportError, DocumentOpenCancellation, DocumentOpenCancelRequest,
    DocumentPipeCancelReceipt, DocumentPipeImportLimits, DocumentPipeImportSession, DocumentPipeReadControl,
    DocumentStage, SharedImageStageError, StagedDocument, StagedDocumentImport};
pub use documents::{
    CreatedDocument, DocumentCreation, DocumentSelection, PersistableDocumentRead,
    PersistableDocumentSelection, PersistedDocumentRead, SelectedDocument, SelectedDocumentMetadata,
    SelectedDocumentMetadataFields, SelectedDocumentName, SelectedDocumentSize, VisualMediaType,
};
#[path = "sharing.rs"]
mod sharing;
mod media_store_revision;
pub use media_store_revision::{
    PrimaryMediaStoreChange, PrimaryMediaStoreRevision, PrimaryMediaStoreRevisionError,
};
mod visual_media;
mod visual_media_metadata;
pub use visual_media_metadata::{VisualMediaIndexedSize, VisualMediaIndexedSizeError};
pub use visual_media::{
    ListedVisualMedia, PrimaryVisualMediaChangeContinuation, PrimaryVisualMediaChangePage,
    PrimaryVisualMediaChangeWindow, VisibleVisualMediaError, VisibleVisualMediaPage,
    VisualMediaCollection, VisualMediaContinuation,
};
#[cfg(any(target_os = "android", all(test, unix)))]
mod gallery_image;
#[cfg(any(target_os = "android", all(test, unix)))]
pub use gallery_image::{GalleryImageError, GalleryImageFileRange, GalleryImageFormat, GalleryImageTarget, PublishedGalleryImage};
#[path = "share_provider.rs"]
mod share_provider;
pub use share_provider::{PrivateSharePath, PrivateShareProvider};
pub use notifications::{AppNotificationChannelPolicy, NotificationChannelGroupState, NotificationImportance, NotificationUpdateAlert, ReportedChannelImportance, TextNotification, TextNotificationPresentation};
#[path = "window_insets.rs"]
mod window_insets;
#[path = "window_screen_policy.rs"]
mod window_screen_policy;
#[path = "window_insets_animation.rs"]
mod window_insets_animation;
pub use window_insets_animation::WindowInsetsAnimation;
#[allow(deprecated)]
pub use window_insets_animation::AppWindowInsetsAnimation;
pub use window_insets::{AppWindowGestureInsets, AppSystemBarIcons, AppWindowBounds, AppWindowBoundsKind, WindowInsets, AppWindowLayout, Insets};
#[allow(deprecated)]
pub use window_insets::AppWindowInsets;
#[path = "ui.rs"]
mod ui;
pub use ui::{HapticFeedback, ToastLength};
#[path = "storage_capacity.rs"]
mod storage_capacity;
pub use storage_capacity::{AppStorageArea, AppStorageCapacity};
#[path = "storage.rs"]
pub(crate) mod storage;
use super::{Env, Error, JValue, LocalClass, LocalInstance, OwnedRef};
use core::{
    ffi::c_void,
    ptr::{addr_of, NonNull},
};
/// An Android Activity’s frame-local launch Intent.
pub type ActivityIntent<'env, 'thread> = intent::ActivityIntent<'env, 'thread>;

/// A frame-local ClassLoader returned by a live Java object or Activity.
pub struct ActivityLoader<'env, 'thread>(OwnedRef<'env, 'thread>);

impl ActivityLoader<'_, '_> {
    /// Borrow this loader. Do not retain the pointer beyond this guard.
    pub fn as_raw(&self) -> NonNull<c_void> {
        self.0.ptr
    }
}

impl<'thread> Env<'thread> {
    /// Acquire the native producer of an app-owned Java Surface.
    /// # Safety
    /// surface is a live android.view.Surface in this VM/frame, belonging
    /// to the app; caller serializes producer operations and Surface lifetime.
    #[cfg(target_os = "android")]
    pub unsafe fn native_window_from_surface(&self, surface: NonNull<c_void>) -> Result<crate::native::NativeWindow, crate::native::WindowError> {
        self.ready_table()?;
        let class = self.find_class(c"android/view/Surface")?;
        // SAFETY: the caller supplies a live same-frame JNI reference.
        if !unsafe { class.is_instance(surface)? } {
            return Err(Error::UnexpectedJavaType("Surface").into());
        }
        // SAFETY: caller guarantees live same-VM app Surface.
        let window = unsafe { crate::native::NativeWindow::from_surface_raw(self.ptr.as_ptr().cast(), surface) };
        if self.exception_pending()? { return Err(Error::PendingException.into()); }
        window.ok_or(crate::native::WindowError::NullWindow)
    }

    /// Create a local Java Surface with its own reference to this app's
    /// native producer. The Java recipient must release the object when done;
    /// deleting the local JNI reference is not Surface.release().
    ///
    /// # Safety
    /// Supply a real Android Surface-backed producer of this app, keep its
    /// consumer alive, and coordinate producer use and synchronization across
    /// languages. This does not display, lock, capture or submit a frame.
    #[cfg(target_os = "android")]
    pub unsafe fn java_surface_from_native_window(
        &self,
        window: &crate::native::NativeWindow,
    ) -> Result<LocalInstance<'_, 'thread>, Error> {
        let table = self.ready_table()?;
        let delete = unsafe { core::ptr::addr_of!((*table).delete_local_ref).read() }
            .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: caller owns the Surface-backed producer and the borrow
        // keeps it live until Android acquires the Java reference.
        let owned = unsafe { window.to_surface_raw(self.ptr.as_ptr().cast()) };
        Ok(LocalInstance(self.owned_ref(owned, delete, "ANativeWindow_toSurface")?))
    }

    /// This app's own sensor manager. No sensor is enabled and nothing is
    /// sampled until a queue is opened and enabled.
    /// # Safety
    /// context is a live app-owned Android Context in this JNI frame.
    #[cfg(target_os="android")]
    #[doc(alias = "app_motion_sensors")]
    #[doc(alias = "SENSOR_SERVICE")]
    pub unsafe fn sensor_manager(&self,context:NonNull<c_void>)->Result<crate::native::SensorManager,Error>{
        let package=unsafe{self.app_package_name(context)}?;
        crate::native::SensorManager::own_package(package).map_err(|_|Error::InvalidComponentName)
    }
    /// Renamed to [`Env::sensor_manager`].
    /// # Safety
    /// Same as [`Env::sensor_manager`].
    #[cfg(target_os="android")]
    #[deprecated(note = "renamed to raw::Env::sensor_manager")]
    pub unsafe fn app_motion_sensors(&self,context:NonNull<c_void>)->Result<crate::native::SensorManager,Error>{
        unsafe{self.sensor_manager(context)}
    }

    /// Read Android's running framework API level (Build.VERSION.SDK_INT).
    /// This is the device SDK level, not the app target SDK or a feature
    /// probe for optional vendor APIs.
    pub fn android_api_level(&self) -> Result<i32, Error> {
        self.find_class(c"android/os/Build$VERSION")?
            .static_int(c"SDK_INT")
    }

    /// Obtain the application's visible loader from the specified Activity.
    ///
    /// # Safety
    /// The Activity must be a live JNI reference to an android.app.Activity
    /// in this VM and usable on the calling thread through this call.
    pub unsafe fn activity_class_loader(
        &self,
        activity: NonNull<c_void>,
    ) -> Result<ActivityLoader<'_, 'thread>, Error> {
        let class = self.find_class(c"android/app/Activity")?;
        let table = self.ready_table()?;
        // SAFETY: stable JNI slots; only typed entries are read.
        let (get, call, delete) = unsafe {
            (
                core::ptr::addr_of!((*table).get_method_id).read(),
                core::ptr::addr_of!((*table).call_object_method_a).read(),
                core::ptr::addr_of!((*table).delete_local_ref).read(),
            )
        };
        let get = get.ok_or(Error::MissingFunction("GetMethodID"))?;
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let env = self.ptr.as_ptr();
        // SAFETY: query a known Java declaration on the live platform class.
        let method = unsafe {
            get(
                env,
                class.0.ptr.as_ptr(),
                c"getClassLoader".as_ptr(),
                c"()Ljava/lang/ClassLoader;".as_ptr(),
            )
        };
        let method = self.checked_pointer(method, "Activity.getClassLoader method ID")?;
        // SAFETY: caller supplies the receiver and the method takes no args.
        let loader = unsafe { call(env, activity.as_ptr(), method.as_ptr(), core::ptr::null()) };
        self.owned_ref(loader, delete, "Activity.getClassLoader")
            .map(ActivityLoader)
    }

    /// Get the defining loader of a live app-owned Java object's runtime
    /// class. Bootstrap-loaded classes return None. Useful when a callback
    /// must bind another trusted, app-bundled declaration.
    /// # Safety
    /// object must be a live Java JNI reference in this thread and VM.
    pub unsafe fn object_class_loader(
        &self,
        object: NonNull<c_void>,
    ) -> Result<Option<ActivityLoader<'_, 'thread>>, Error> {
        let object_class = self.find_class(c"java/lang/Object")?;
        // SAFETY: caller supplies live object, exact Object.getClass result.
        let class = unsafe {
            calls::object_no_args(
                self,
                object,
                &object_class,
                c"getClass",
                c"()Ljava/lang/Class;",
                "Object.getClass",
            )
        }?;
        let class_class = self.find_class(c"java/lang/Class")?;
        // SAFETY: live Class returned by Object.getClass.
        match unsafe {
            calls::object_no_args(
                self,
                class.ptr,
                &class_class,
                c"getClassLoader",
                c"()Ljava/lang/ClassLoader;",
                "Class.getClassLoader",
            )
        } {
            Ok(loader) => Ok(Some(ActivityLoader(loader))),
            Err(Error::NullResult(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Hand off a generated Runnable to Activity.runOnUiThread. Android
    /// calls it immediately on the UI thread or keeps it queued otherwise.
    ///
    /// # Safety
    /// The Activity must be a live reference to android.app.Activity in
    /// the same VM and usable on this thread; callback must be a live
    /// java.lang.Runnable usable in this environment.
    pub unsafe fn activity_run_on_ui_thread(
        &self,
        activity: NonNull<c_void>,
        callback: &LocalInstance<'_, '_>,
    ) -> Result<(), Error> {
        let class = self.find_class(c"android/app/Activity")?;
        let table = self.ready_table()?;
        // SAFETY: stable JNI slots; only typed entries are read.
        let (get, call) = unsafe {
            (
                core::ptr::addr_of!((*table).get_method_id).read(),
                core::ptr::addr_of!((*table).call_void_method_a).read(),
            )
        };
        let get = get.ok_or(Error::MissingFunction("GetMethodID"))?;
        let call = call.ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let env = self.ptr.as_ptr();
        // SAFETY: match the exact API signature for Activity.runOnUiThread.
        let method = unsafe {
            get(
                env,
                class.0.ptr.as_ptr(),
                c"runOnUiThread".as_ptr(),
                c"(Ljava/lang/Runnable;)V".as_ptr(),
            )
        };
        let method = self.checked_pointer(method, "Activity.runOnUiThread method ID")?;
        let args = [JValue {
            object: callback.as_raw(),
        }];
        // SAFETY: caller supplies live references of the required types.
        unsafe { call(env, activity.as_ptr(), method.as_ptr(), args.as_ptr()) };
        if self.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(())
        }
    }
}

impl LocalClass<'_, '_> {
    /// Compare the defining loader's parent with the supplied live loader.
    /// A bootstrap-defined class is not a match, even for a null parent.
    ///
    /// # Safety
    /// expected must be None or a live java.lang.ClassLoader in this VM
    /// usable on the same thread throughout this call.
    pub(crate) unsafe fn defining_parent_matches(
        &self,
        expected: Option<NonNull<c_void>>,
    ) -> Result<bool, Error> {
        let env = self.0.env;
        let class_class = env.find_class(c"java/lang/Class")?;
        // SAFETY: self is a live Java Class; exact no-argument signature.
        let loader = match unsafe {
            calls::object_no_args(
                env,
                self.0.ptr,
                &class_class,
                c"getClassLoader",
                c"()Ljava/lang/ClassLoader;",
                "Class.getClassLoader",
            )
        } {
            Ok(loader) => loader,
            Err(Error::NullResult(_)) => return Ok(false),
            Err(error) => return Err(error),
        };
        let loader_class = env.find_class(c"java/lang/ClassLoader")?;
        // SAFETY: getter returned a live ClassLoader.
        let parent = match unsafe {
            calls::object_no_args(
                env,
                loader.ptr,
                &loader_class,
                c"getParent",
                c"()Ljava/lang/ClassLoader;",
                "ClassLoader.getParent",
            )
        } {
            Ok(parent) => Some(parent),
            Err(Error::NullResult(_)) => None,
            Err(error) => return Err(error),
        };
        match (parent.as_ref(), expected) {
            (None, None) => Ok(true),
            (Some(actual), Some(expected)) => {
                let table = env.ready_table()?;
                // SAFETY: JNI slot 24 compares references by object identity.
                let same = unsafe { addr_of!((*table).is_same_object).read() }
                    .ok_or(Error::MissingFunction("IsSameObject"))?;
                // SAFETY: both references are live in this VM.
                Ok(unsafe { same(env.ptr.as_ptr(), actual.ptr.as_ptr(), expected.as_ptr()) } != 0)
            }
            _ => Ok(false),
        }
    }
}

#[cfg(target_os = "android")]
mod java_shared_memory;
#[cfg(target_os = "android")]
pub use java_shared_memory::JavaSharedMemoryError;

#[cfg(target_os = "android")]
mod java_bitmap;
#[cfg(target_os = "android")]
pub use java_bitmap::{AppBitmapError, AppBitmapRgbaRows, AppBitmapRgbaRowsMut};
#[cfg(all(feature = "ui", target_os = "android"))]
pub use widgets::caption_bitmap::{CaptionBitmap, CaptionError, CaptionStyle};
// Exercise the size limits on the host without the Android JNI adapter.
#[cfg(all(feature = "ui", test, not(target_os = "android")))]
#[path = "../ui/android/caption_bitmap.rs"]
mod caption_bitmap;
#[cfg(target_os = "android")]
mod visual_media_thumbnail;
#[cfg(target_os = "android")]
pub use visual_media_thumbnail::{
    VisualMediaThumbnailCancelRequest, VisualMediaThumbnailCancellation, VisualMediaThumbnailError,
};

#[cfg(target_os = "android")]
mod java_hardware_buffer;

mod direct_bytes;
pub use direct_bytes::DirectBytesError;
mod key_character;
pub use key_character::{AppKeyCharacter, AppKeyCharacterError};
#[cfg(target_os = "android")]
mod java_motion_event;

#[cfg(target_os = "android")]
mod java_surface_texture;
#[cfg(target_os = "android")]
pub use java_surface_texture::SurfaceTexture;
#[cfg(target_os = "android")]
#[allow(deprecated)]
pub use java_surface_texture::AppSurfaceTextureProducer;

#[cfg(all(target_os = "android", any(feature = "ui", feature = "network")))]
#[path = "framework.rs"]
mod framework;
#[cfg(all(target_os = "android", any(feature = "ui", feature = "network")))]
pub(crate) use framework::VM as PROCESS_VM;
#[cfg(all(target_os = "android", feature = "network"))]
#[path = "../network/android.rs"]
mod network;
#[cfg(all(target_os = "android", feature = "network"))]
pub(crate) use network::{client as network_client, inspect_tls, tls_engine};

#[cfg(all(feature = "ui", any(target_os = "android", test)))]
#[path = "../ui/android/row_layout.rs"]
mod widget_row_layout;
#[cfg(all(feature = "ui", any(target_os = "android", test)))]
#[path = "../ui/android/list_count.rs"]
mod widget_list_count;
#[cfg(all(feature = "ui", target_os = "android"))]
#[path = "../ui/android/widgets.rs"]
mod widgets;
#[cfg(all(feature = "ui", target_os = "android"))]
pub use widgets::with_ui_env;
#[cfg(all(feature = "ui", target_os = "android"))]
#[doc(hidden)]
pub use widgets::UiHost;
