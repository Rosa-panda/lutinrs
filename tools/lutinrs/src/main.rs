//! Host-only CLI for creating and validating Rust Android bridge projects.
#![forbid(unsafe_code)]
use clap::{Parser, Subcommand, ValueEnum};
use lutin_android_bridge::native::{ApiEligibility, NativeFacility};
use std::{
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
};

mod private_service_callback;
mod private_service_component;
mod project;
mod ui_apk;
mod spec;
mod telecom_binding;

#[derive(Parser)]
#[command(version, about = "Rust Android integration toolkit")]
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
    /// Build a debug NativeActivity APK with Rust document and permission callbacks.
    UiApk {
        #[arg(long, default_value = "aarch64-linux-android")]
        target: String,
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
    /// Create a standalone Android app pinned to a public LutinRS Git commit.
    New {
        name: String,
        #[arg(long)]
        rev: String,
        #[arg(long)]
        package_id: Option<String>,
        /// Use LutinRS's Rust-owned NativeActivity entry without android-activity.
        #[arg(long)]
        direct_native: bool,
        /// Draw one simple app-owned frame on window events; requires --direct-native.
        #[arg(long, requires = "direct_native")]
        visible_frame: bool,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
}

fn run(command: Command) -> Result<(), Box<dyn std::error::Error>> {
    match command {
        Command::UiApk { target } => ui_apk::build(&target)?,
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
            direct_native,
            visible_frame,
            output,
        } => {
            let output = output.unwrap_or_else(|| PathBuf::from(&name));
            let host = if visible_frame {
                project::ActivityHost::DirectNativeVisible
            } else if direct_native {
                project::ActivityHost::DirectNative
            } else {
                project::ActivityHost::AndroidActivity
            };
            project::create(&output, &name, &rev, package_id.as_deref(), host)?;
            println!("Created {}", output.display());
            println!("From that directory: cargo apk build");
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
