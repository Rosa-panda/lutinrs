#!/usr/bin/env python3
"""Add the media acceptance path to a newly generated external consumer."""
from pathlib import Path
import shutil
import sys

root = Path(__file__).resolve().parents[3]
app = Path(sys.argv[1]) / "src" / "lib.rs"
source = app.read_text(encoding="utf-8")

def replace_once(old, new):
    global source
    if source.count(old) != 1:
        raise ValueError(f"expected one generated starter anchor: {old!r}")
    source = source.replace(old, new)

replace_once('#[path = "../callback.rs"]', 'mod device;\nmod media;\n\n#[path = "../callback.rs"]')
replace_once(
    '    log::info!("Android delivered Runnable.run() to Rust");',
    """    // SAFETY: this callback still owns Android's current JNI frame.
    if let Err(error) = unsafe { Env::from_raw(ptr) }
        .map_err(|e| format!("{e:?}"))
        .and_then(|env| device::report(&env))
    {
        log::error!("Independent consumer runtime evidence failed: {error}");
        return;
    }
    log::info!("Android delivered Runnable.run() to Rust");""",
)
guards = [expr for expr in ("submitted", "self.submitted")
          if source.count(f"Ok(()) => {expr} = true,") == 1]
if len(guards) != 1:
    raise ValueError("expected exactly one generated host submission guard")
guard = guards[0]
# Android can recreate NativeActivity in the same PID during initial
# configuration. This smoke contract is per process, not per instance.
# Gate the attempt before submission; never filter duplicate evidence.
if guard == "self.submitted":
    replace_once(
        "if matches!(event, ActivityEvent::Resume) && !self.submitted {",
        "if matches!(event, ActivityEvent::Resume) && !self.submitted && device::claim_process() {",
    )
else:
    replace_once(
        "PollEvent::Main(MainEvent::Resume { .. }) if !submitted => match submit_host(&app) {",
        "PollEvent::Main(MainEvent::Resume { .. }) if !submitted && device::claim_process() => match submit_host(&app) {",
    )
replace_once(
    f"Ok(()) => {guard} = true,",
    """Ok(()) => {
                    SUBMITTED = true;
                    // The independent fixture owns its native resources on one worker.
                    // It holds no Activity or JVM references.
                    if let Err(error) = std::thread::Builder::new()
                        .name("consumer-media".into())
                        .spawn(|| match media::verify() {
                            Ok(()) => log::info!("Independent consumer verified limited BT.709 RGBA"),
                            Err(error) => log::error!("Independent consumer media failed: {error}"),
                        })
                    {
                        log::error!("Independent consumer media failed to start: {error}");
                    }
                },""".replace("SUBMITTED", guard),
)
for module in ("device.rs", "media.rs"):
    shutil.copyfile(Path(__file__).with_name(module), app.with_name(module))
shutil.copyfile(root / "examples/runnable/src/avc_bt709_container.inc",
                app.with_name("avc_bt709_container.inc"))
# Only this fixture adds media; the generated callback app stays core-only.
manifest = app.parents[1] / "Cargo.toml"
toml = manifest.read_text(encoding="utf-8")
target = "[target.'cfg(target_os = \"android\")'.dependencies]"
before, section = toml.split(target)
if section.count("default-features = false") != 1:
    raise ValueError("expected one Android bridge dependency")
section = section.replace("default-features = false", 'default-features = false, features = ["media-codec"]')
manifest.write_text(before + target + section, encoding="utf-8")
app.write_text(source, encoding="utf-8")
