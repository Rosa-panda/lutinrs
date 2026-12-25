mod callback;
mod frames;
mod private_service_spec;
use callback::CALLBACK_SPEC;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // NDK r27 links Android shared libraries at 4 KiB by default.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android")
        && std::env::var("CARGO_CFG_TARGET_POINTER_WIDTH").as_deref() == Ok("64")
    {
        println!("cargo:rustc-link-arg-cdylib=-Wl,-z,max-page-size=16384");
        println!("cargo:rustc-link-arg-cdylib=-Wl,-z,common-page-size=16384");
    }
    println!("cargo:rerun-if-changed=callback.rs");
    println!("cargo:rerun-if-changed=frames.rs");
    let bytes = CALLBACK_SPEC
        .emit_dex()
        .expect("emit app-owned Runnable DEX");
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo OUT_DIR"));
    std::fs::write(out.join("callback.dex"), bytes).expect("write Android callback asset");
    std::fs::write(
        out.join("frame.dex"),
        frames::FRAME_SPEC.emit_dex().expect("emit FrameCallback"),
    )
    .expect("write frame callback asset");
    std::fs::write(
        out.join("handler.dex"),
        frames::HANDLER_SPEC
            .emit_dex()
            .expect("emit Handler Runnable"),
    )
    .expect("write Handler callback asset");
    std::fs::write(
        out.join("voip-consumer.dex"),
        frames::BOOLEAN_CONSUMER_SPEC
            .emit_dex()
            .expect("emit synthetic VoIP Consumer"),
    )
    .expect("write private Consumer fixture");
    let network = lutin_android_bridge::default_network_callback_class(
        "Ldev/lutinrs/runnable/NetworkFixtureCallback;",
    ).expect("emit owned NetworkCallback subclass");
    std::fs::write(out.join("network-callback.dex"), network)
        .expect("write private NetworkCallback fixture");
    let delivery = lutin_android_bridge::default_network_policy_callback_class(
        "Ldev/lutinrs/runnable/NetworkDeliveryCallback;",
    )
    .expect("emit default-network delivery callback");
    std::fs::write(out.join("network-delivery.dex"), delivery)
        .expect("write default-network delivery fixture");
    println!("cargo:rerun-if-changed=private_service_spec.rs");
    let private_service = lutin_android_bridge::private_service_connection_spec(
        private_service_spec::PRIVATE_CONNECTION_CLASS,
    ).emit_dex().expect("emit app-private ServiceConnection callback");
    std::fs::write(out.join("private-service-connection.dex"), private_service)
        .expect("write app-private ServiceConnection fixture");
    let trim = lutin_android_bridge::app_trim_callback_class(
        "Ldev/lutinrs/runnable/TrimCallback;",
    ).expect("emit app memory callbacks");
    std::fs::write(out.join("app-trim-callback.dex"), trim)
        .expect("write app memory callback fixture");

    let route_listener = lutin_android_bridge::communication_route_listener_spec(
        "Ldev/lutinrs/runnable/OwnCommunicationRouteListener;",
    ).expect("declare app-owned communication route listener")
        .emit_dex().expect("emit app-owned communication route listener");
    std::fs::write(out.join("communication-route-listener.dex"), route_listener)
        .expect("write communication route listener fixture");

    let focus_listener = lutin_android_bridge::audio_focus_listener_spec(
        "Ldev/lutinrs/runnable/OwnAudioFocusListener;",
    ).expect("declare app-owned focus listener")
        .emit_dex().expect("emit app-owned focus listener");
    std::fs::write(out.join("audio-focus-listener.dex"), focus_listener)
        .expect("write audio focus listener fixture");

    let predictive = lutin_android_bridge::app_back_animation_spec(
        "Ldev/lutinrs/runnable/OwnPredictiveBackListener;",
    ).expect("declare app predictive Back listener").emit_dex().expect("emit app predictive Back listener");
    std::fs::write(out.join("app-back-animation.dex"), predictive)
        .expect("write app predictive Back fixture");

    let app_back = lutin_android_bridge::app_back_listener_spec(
        "Ldev/lutinrs/runnable/OwnBackListener;",
    ).expect("declare app window Back listener").emit_dex().expect("emit app Back listener");
    std::fs::write(out.join("app-back-listener.dex"), app_back)
        .expect("write app Back fixture");

    let preferences = lutin_android_bridge::preferences_listener_spec(
        "Ldev/lutinrs/runnable/OwnPreferencesListener;",
    ).expect("declare app-private preferences listener").emit_dex().expect("emit app-private preferences listener");
    std::fs::write(out.join("preferences-listener.dex"), preferences)
        .expect("write preferences listener fixture");

    let audio_inventory = lutin_android_bridge::audio_output_callback_class(
        "Ldev/lutinrs/runnable/AudioOutputInventory;",
    ).expect("emit app audio output inventory callback");
    std::fs::write(out.join("audio-output-inventory.dex"), audio_inventory)
        .expect("write audio output inventory fixture");

}
