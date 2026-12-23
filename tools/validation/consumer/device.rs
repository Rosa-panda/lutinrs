//! Test-fixture-only, app-process evidence; no device or account identifiers.
use lutin_android_bridge::raw::Env;

unsafe extern "C" {
    fn getpagesize() -> core::ffi::c_int;
}

pub(super) fn page_size() -> Result<usize, String> {
    // SAFETY: bionic's public getpagesize takes no inputs and returns c_int.
    let page = unsafe { getpagesize() };
    if !(4096..=65536).contains(&page) || !(page as u32).is_power_of_two() {
        return Err(format!("unexpected consumer page size: {page}"));
    }
    Ok(page as usize)
}

pub(super) fn report(env: &Env<'_>) -> Result<(), String> {
    let api = env.android_api_level().map_err(|e| format!("runtime API: {e:?}"))?;
    let page = page_size()?;
    if api < 35 {
        return Err(format!("unexpected consumer API level: {api}"));
    }
    log::info!(
        "Independent consumer runtime api={api} arch={} page={page}",
        std::env::consts::ARCH
    );
    Ok(())
}
