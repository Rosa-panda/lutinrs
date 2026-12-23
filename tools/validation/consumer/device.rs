//! Test-fixture-only, app-process evidence; no device or account identifiers.
use lutin_android_bridge::raw::Env;

unsafe extern "C" {
    fn getpagesize() -> core::ffi::c_int;
}

pub(super) fn report(env: &Env<'_>) -> Result<(), String> {
    let api = env.android_api_level().map_err(|e| format!("runtime API: {e:?}"))?;
    // SAFETY: bionic's public getpagesize takes no inputs and returns c_int.
    let page = unsafe { getpagesize() };
    if api < 35 || page <= 0 || !(page as u32).is_power_of_two() {
        return Err(format!("unexpected consumer runtime: API {api}, page {page}"));
    }
    log::info!(
        "Independent consumer runtime api={api} arch={} page={page}",
        std::env::consts::ARCH
    );
    Ok(())
}
