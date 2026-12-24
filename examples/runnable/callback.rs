use lutin_android_bridge::{InterfaceSpec, Method};

pub const RUN: Method<'static> = Method {
    name: "run",
    params: &[],
    ret: "V",
};
pub const CALLBACK_SPEC: InterfaceSpec<'static> = InterfaceSpec::new(
    "Ldev/lutinrs/runnable/Callback;",
    "Ljava/lang/Runnable;",
    &[RUN],
);
