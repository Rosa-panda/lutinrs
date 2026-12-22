use lutin_android_bridge::{InterfaceSpec, Method};
pub const DO_FRAME: Method<'static> = Method {
    name: "doFrame",
    params: &["J"],
    ret: "V",
};
pub const FRAME_SPEC: InterfaceSpec<'static> = InterfaceSpec::new(
    "Ldev/lutinrs/runnable/RenderFrame;",
    "Landroid/view/Choreographer$FrameCallback;",
    &[DO_FRAME],
);

pub const RUN_HANDLER: Method<'static> = Method {
    name: "run",
    params: &[],
    ret: "V",
};
pub const HANDLER_SPEC: InterfaceSpec<'static> = InterfaceSpec::new(
    "Ldev/lutinrs/runnable/PostedHandler;",
    "Ljava/lang/Runnable;",
    &[RUN_HANDLER],
);

pub const ACCEPT_BOOLEAN: Method<'static> = Method {
    name: "accept",
    params: &["Ljava/lang/Object;"],
    ret: "V",
};
pub const BOOLEAN_CONSUMER_SPEC: InterfaceSpec<'static> = InterfaceSpec::new(
    "Ldev/lutinrs/runnable/SmokeVoipConsumer;",
    "Ljava/util/function/Consumer;",
    &[ACCEPT_BOOLEAN],
);
