//! Test-fixture-only, app-process evidence; no device or account identifiers.
use lutin_android_bridge::{native::NativePageSize, raw::Env};
use std::sync::atomic::{AtomicBool, Ordering};

/// This disposable acceptance exercise runs once per app process, even
/// when Android creates another Activity instance in that process.
pub(super) fn claim_process() -> bool {
    static ATTEMPTED: AtomicBool = AtomicBool::new(false);
    !ATTEMPTED.swap(true, Ordering::Relaxed)
}

pub(super) fn page_size() -> Result<usize, String> {
    let page = NativePageSize::current().map_err(|e| format!("native page size: {e}"))?.bytes();
    if !(4096..=65536).contains(&page) {
        return Err(format!("unexpected consumer page size: {page}"));
    }
    Ok(page)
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
