#!/usr/bin/env sh
# Verify owned/borrowed distinctions on the actual Android Rust target.
set -eu
target=${1:?Android target}
rlib=${2:?Canonical Android bridge library}
test -f "$rlib"
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
cd "$scratch"
compile() {
    rustc --target "$target" --edition=2021 --crate-type=lib --emit=metadata \
        --extern "lutin_android_bridge=$rlib" -L "dependency=$(dirname "$rlib")" "$1"
}
must_reject() {
    if compile "$1" >stderr 2>&1; then
        printf 'Unexpectedly accepted invalid JNI resource lifetime: %s\n' "$1" >&2
        exit 1
    fi
    expected=${2:-E0505}
    if ! grep -Fq "error[$expected]" stderr; then cat stderr >&2; exit 1; fi
}
cat > allowed.rs <<'RS'
use lutin_android_bridge::audio::{AppOutputPermit, AudioRenderControl};
use lutin_android_bridge::raw::android::{CommunicationAudioSession, MainThread};
use core::mem::MaybeUninit;
use lutin_android_bridge::native::{AppLocalBinder, AppMotionSnapshot, JavaSharedMemory, NativeVulkanF16Transfer};
use lutin_android_bridge::raw::android::AppSurfaceTextureProducer;
pub fn motion(owner: AppMotionSnapshot) {
    let view = owner.event();
    let _ = view.event_type();
    drop(owner);
}
pub fn texture(owner: AppSurfaceTextureProducer<'_, '_>) {
    let window = owner.window();
    let _ = window.dimensions();
    drop(owner);
}
pub unsafe fn memory(owner: JavaSharedMemory) {
    let mapping = unsafe { owner.map_read().unwrap() };
    let _ = mapping.size();
    drop(mapping);
    drop(owner);
}
pub fn binder_reply<'a>(owner: AppLocalBinder, storage: &'a mut [MaybeUninit<u8>]) -> &'a [u8] {
    let reply = owner.exchange_bytes_into(0, b"app-owned sample", storage).unwrap();
    drop(owner);
    reply
}
pub fn f16_row(transfer: &NativeVulkanF16Transfer) -> Option<&[[u8; 8]]> {
    transfer.pixel_row(0)
}

pub fn owned_output(
    session: &mut CommunicationAudioSession<'_, '_>,
    owner: &MainThread<'_, '_>,
    render: AudioRenderControl,
) -> AppOutputPermit {
    session.attach_owned_output(owner, render).unwrap();
    session.arm_owned_output(owner).unwrap()
}

RS
cat > motion.rs <<'RS'
use lutin_android_bridge::native::AppMotionSnapshot;
pub fn invalid(owner: AppMotionSnapshot) {
    let view = owner.event();
    drop(owner);
    let _ = view.event_type();
}
RS
cat > texture.rs <<'RS'
use lutin_android_bridge::raw::android::AppSurfaceTextureProducer;
pub fn invalid(owner: AppSurfaceTextureProducer<'_, '_>) {
    let producer = owner.window();
    drop(owner);
    let _ = producer.dimensions();
}
RS
cat > memory.rs <<'RS'
use lutin_android_bridge::native::JavaSharedMemory;
pub unsafe fn invalid(owner: JavaSharedMemory) {
    let mapping = unsafe { owner.map_read().unwrap() };
    drop(owner);
    let _ = mapping.size();
}
RS
cat > binder_stack.rs <<'RS'
use core::mem::MaybeUninit;
use lutin_android_bridge::native::AppLocalBinder;
pub fn invalid(owner: &AppLocalBinder) -> &[u8] {
    let mut destination = [MaybeUninit::uninit(); 32];
    owner.exchange_bytes_into(0, b"local", &mut destination).unwrap()
}
RS
cat > binder_reuse.rs <<'RS'
use core::mem::MaybeUninit;
use lutin_android_bridge::native::AppLocalBinder;
pub fn invalid(owner: &AppLocalBinder) {
    let mut destination = [MaybeUninit::uninit(); 32];
    let first = owner.exchange_bytes_into(0, b"first", &mut destination).unwrap();
    let _ = owner.exchange_bytes_into(0, b"second", &mut destination);
    let _ = first.len();
}
RS
cat > f16_drop.rs <<'RS'
use lutin_android_bridge::native::NativeVulkanF16Transfer;
pub fn invalid(owner: NativeVulkanF16Transfer) {
    let row = owner.pixel_row(0);
    drop(owner);
    let _ = row.map(|v| v.len());
}
RS
cat > f16_reuse.rs <<'RS'
use lutin_android_bridge::native::NativeVulkanF16Transfer;
pub fn invalid(owner: &mut NativeVulkanF16Transfer) {
    let row = owner.pixel_row(0);
    let _ = owner.submit_copy();
    let _ = row.map(|v| v.len());
}
RS
cat > duplicated_render_control.rs <<'RS'
use lutin_android_bridge::audio::AudioRenderControl;
use lutin_android_bridge::raw::android::{CommunicationAudioSession, MainThread};
pub fn invalid(
    session: &mut CommunicationAudioSession<'_, '_>,
    owner: &MainThread<'_, '_>,
    mut control: AudioRenderControl,
) {
    session.attach_owned_output(owner, control).unwrap();
    let _ = control.resume();
}
RS
compile allowed.rs
must_reject motion.rs
must_reject texture.rs
must_reject memory.rs
must_reject binder_stack.rs E0515
must_reject binder_reuse.rs E0499
must_reject f16_drop.rs
must_reject f16_reuse.rs E0502
must_reject duplicated_render_control.rs E0382
printf 'Rust JNI, Binder and Vulkan app resource lifetimes verified: %s\n' "$target"
