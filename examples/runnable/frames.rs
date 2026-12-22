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
