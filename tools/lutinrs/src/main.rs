//! Host-only CLI for creating and validating Rust Android bridge projects.
#![forbid(unsafe_code)]
use clap::{Parser, Subcommand, ValueEnum};
use lutin_android_bridge::native::{ApiEligibility, NativeFacility};
use std::{
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
};

mod doctor;
mod mcp;
mod remote;
mod private_service_callback;
mod private_service_component;
mod project;
mod ui_apk;
mod spec;
mod starter;
mod telecom_binding;

#[derive(Parser)]
#[command(name = "cargo lutinrs", version, about = "New app, APK packaging and environment check for LutinRS. Look up APIs with `cargo api`")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Clone, Copy, ValueEnum)]
enum AndroidAbi {
    #[value(name = "arm64-v8a")]
    Arm64,
    #[value(name = "armeabi-v7a")]
    Armv7,
    X86,
    #[value(name = "x86_64")]
    X86_64,
}
impl AndroidAbi {
    fn lp64(self) -> bool {
        matches!(self, Self::Arm64 | Self::X86_64)
    }
}

#[derive(Subcommand)]
enum Command {
    /// Create a runnable app with a UI and a cancellable background task.
    #[command(display_order = 1)]
    New {
        name: String,
        /// Depend on a published LutinRS commit instead of this checkout.
        #[arg(long)]
        rev: Option<String>,
        #[arg(long)]
        package_id: Option<String>,
        /// LutinRS checkout to depend on. Defaults to Cargo's selected checkout, or the build checkout when run directly.
        #[arg(long)]
        library: Option<PathBuf>,
        /// Callback smoke app on the android-activity adapter, without a UI.
        #[arg(long, requires = "rev", conflicts_with = "direct_native")]
        callback_only: bool,
        /// Callback smoke app on LutinRS's Rust-owned NativeActivity entry.
        #[arg(long, requires = "rev")]
        direct_native: bool,
        /// Draw one simple app-owned frame on window events; requires --direct-native.
        #[arg(long, requires = "direct_native")]
        visible_frame: bool,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Build and sign the APK of the app in the current directory.
    #[command(display_order = 2, alias = "ui-apk")]
    Apk {
        /// Use x86_64-linux-android for the emulator.
        #[arg(long, default_value = "aarch64-linux-android")]
        target: String,
        /// Not debuggable, signed with your own keystore: CARGO_APK_RELEASE_KEYSTORE
        /// and CARGO_APK_RELEASE_KEYSTORE_PASSWORD, or [package.metadata.android.signing.release].
        #[arg(long)]
        release: bool,
    },
    /// Check the Android build environment and print how to fix what is missing.
    #[command(display_order = 3)]
    Doctor,
    /// Operate a running app over adb: read its page as text, tap, type, wait.
    ///
    /// Requests: `screen`, `tap TARGET`, `hold TARGET`, `row LIST N [ACTION]`,
    /// `rows LIST FROM COUNT [CONTAINING]`, `type FIELD TEXT`, `submit FIELD`, `read FIELD`,
    /// `scroll LIST N`, `drag TARGET X Y`, `touch TARGET "X Y".."`, `back`, `wait SECONDS TEXT`,
    /// `start [PACKAGE]`, `apps`. TARGET is a control name or text it shows; LIST may be ""
    /// when the page has one list. For the whole device: `shot FILE.png`,
    /// `device-screen`, `device-tap TEXT`, `device-tap X Y`, `device-key KEY`.
    #[command(display_order = 4)]
    Ui {
        /// Device serial, needed when several are connected.
        #[arg(short, long)]
        serial: Option<String>,
        /// Package name, needed when several apps are running.
        #[arg(short, long)]
        package: Option<String>,
        #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
        request: Vec<String>,
    },
    /// Serve the same operations to an AI as an MCP server on stdin and stdout.
    #[command(display_order = 5)]
    Mcp {
        #[arg(short, long)]
        serial: Option<String>,
        #[arg(short, long)]
        package: Option<String>,
    },
    /// Emit tab-separated minimum API eligibility, without querying a device.
    Capabilities {
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
        api: u32,
        #[arg(long, value_enum)]
        abi: AndroidAbi,
    },
    /// Check a callback declaration without writing files.
    Validate { spec: PathBuf },
    /// Generate DEX from a declaration; refuse to overwrite an existing file.
    Emit {
        spec: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Emit the app-owned ServiceConnection callback class as a single DEX.
    PrivateServiceCallback {
        #[arg(long)]
        package_id: String,
        #[arg(long)]
        class: Option<String>,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Emit an app-private Service subclass with a Rust onBind entry.
    PrivateServiceComponent {
        #[arg(long)]
        package_id: String,
        #[arg(long)]
        service_class: Option<String>,
        #[arg(long)]
        library: String,
        /// Also emit onUnbind and onRebind. Both native symbols are required.
        #[arg(long)]
        binding_lifecycle: bool,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Create an inert Telecom service DEX and a protected manifest overlay.
    TelecomBinding {
        #[arg(long)]
        package_id: String,
        #[arg(long)]
        service_class: Option<String>,
        #[arg(short, long)]
        output: PathBuf,
    },
}

fn run(command: Command) -> Result<(), Box<dyn std::error::Error>> {
    match command {
        Command::Apk { target, release } => {
            let level = doctor::target_sdk(&std::env::current_dir()?)?;
            doctor::require(&target, level)?;
            ui_apk::build(&target, release)?;
        }
        Command::Ui { serial, package, request } => {
            let mut device = remote::Device::new(serial, package);
            let parts: Vec<&str> = request.iter().map(String::as_str).collect();
            let text = match parts[..] {
                ["apps"] => device.apps()?.join("\n"),
                ["start"] => device.start(None)?,
                ["start", package] => device.start(Some(package.into()))?,
                ["shot", file] => {
                    std::fs::write(file, device.screenshot()?)?;
                    String::new()
                }
                ["device-screen"] => device.device_screen()?,
                ["device-tap", x, y] => device.device_tap(x.parse()?, y.parse()?).map(|()| String::new())?,
                ["device-tap", text] => device.device_tap_text(text).map(|()| String::new())?,
                ["device-key", key] => device.device_key(key).map(|()| String::new())?,
                _ => device.ask(&parts)?,
            };
            println!("{}", text.trim_end());
        }
        Command::Mcp { serial, package } => mcp::serve(remote::Device::new(serial, package))?,
        Command::Doctor => {
            let level = doctor::target_sdk(&std::env::current_dir()?).unwrap_or(35);
            doctor::require("aarch64-linux-android", level)?;
            println!("Ready to build (target SDK {level})");
        }
        Command::Capabilities { api, abi } => {
            let mut stdout = io::stdout().lock();
            writeln!(stdout, "capability\tminimum_api\teligibility")?;
            for &facility in NativeFacility::ALL {
                let minimum = facility.requirement(abi.lp64()).min_api;
                let eligibility = match facility.eligibility(api, abi.lp64()) {
                    ApiEligibility::TooOld { .. } => "too-old",
                    ApiEligibility::ApiEligible => "api-eligible",
                    ApiEligibility::NeedsRuntimeProbe => "needs-runtime-probe",
                };
                writeln!(stdout, "{}\t{}\t{}", facility.key(), minimum, eligibility)?;
            }
        }
        Command::Validate { spec: path } => {
            let bytes = spec::emit(&path)?;
            println!("Valid callback declaration ({} DEX bytes)", bytes.len());
        }
        Command::Emit { spec: path, output } => {
            let bytes = spec::emit(&path)?;
            project::write_new(&output, &bytes)?;
            println!("Wrote {} DEX bytes to {}", bytes.len(), output.display());
        }
        Command::PrivateServiceCallback { package_id, class, output } => {
            let name = private_service_callback::emit(&output, &package_id, class.as_deref())?;
            println!("Wrote private ServiceConnection DEX for {name} to {}", output.display());
        }
        Command::PrivateServiceComponent { package_id, service_class, library, binding_lifecycle, output } => {
            let service = private_service_component::create(
                &output, &package_id, service_class.as_deref(), &library, binding_lifecycle,
            )?;
            println!("Created non-exported app service artifacts for {service} in {}", output.display());
            println!("No APK or permission was changed.");
        }
        Command::TelecomBinding {
            package_id,
            service_class,
            output,
        } => {
            let service = telecom_binding::create(&output, &package_id, service_class.as_deref())?;
            println!(
                "Created protected service artifacts for {service} in {}",
                output.display()
            );
            println!("No APK or permission was changed; integrate the DEX and manifest overlay explicitly.");
        }
        Command::New {
            name,
            rev,
            package_id,
            library,
            callback_only,
            direct_native,
            visible_frame,
            output,
        } => {
            let output = output.unwrap_or_else(|| PathBuf::from(&name));
            let host = if visible_frame {
                Some(project::ActivityHost::DirectNativeVisible)
            } else if direct_native {
                Some(project::ActivityHost::DirectNative)
            } else if callback_only {
                Some(project::ActivityHost::AndroidActivity)
            } else {
                None
            };
            if let (Some(host), Some(rev)) = (host, &rev) {
                project::create(&output, &name, rev, package_id.as_deref(), host)?;
                println!("Created {}", output.display());
                println!("From that directory: cargo apk build");
                return Ok(());
            }
            let library = library.unwrap_or_else(|| {
                // `cargo run` selects the checkout even from a generated app.
                // A shared binary can have a different build-time path.
                let tool = std::env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from)
                    .filter(|dir| {
                        dir.is_absolute() && dir.ends_with("tools/lutinrs")
                            && std::env::var("CARGO_PKG_NAME").as_deref() == Ok(env!("CARGO_PKG_NAME"))
                    })
                    .unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into());
                tool.ancestors().nth(2).unwrap_or(&tool).to_owned()
            });
            starter::create(&output, &name, package_id.as_deref(), &library, rev.as_deref())?;
            println!("Created {}. Start at src/lib.rs; notes are in AGENTS.md", output.display());
            println!("Next: cd {} && cargo lutinrs apk", output.display());
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    match run(Cli::parse().command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("lutinrs: {error}");
            ExitCode::FAILURE
        }
    }
}
