//! Host-only CLI for creating and validating Rust Android bridge projects.
#![forbid(unsafe_code)]
use clap::{Parser, Subcommand};
use std::{path::PathBuf, process::ExitCode};

mod project;
mod spec;

#[derive(Parser)]
#[command(version, about = "Rust Android integration toolkit")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Check a callback declaration without writing files.
    Validate { spec: PathBuf },
    /// Generate DEX from a declaration; refuse to overwrite an existing file.
    Emit {
        spec: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Create a standalone Runnable app pinned to a public LutinRS Git commit.
    New {
        name: String,
        #[arg(long)]
        rev: String,
        #[arg(long)]
        package_id: Option<String>,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
}

fn run(command: Command) -> Result<(), Box<dyn std::error::Error>> {
    match command {
        Command::Validate { spec: path } => {
            let bytes = spec::emit(&path)?;
            println!("Valid callback declaration ({} DEX bytes)", bytes.len());
        }
        Command::Emit { spec: path, output } => {
            let bytes = spec::emit(&path)?;
            project::write_new(&output, &bytes)?;
            println!("Wrote {} DEX bytes to {}", bytes.len(), output.display());
        }
        Command::New {
            name,
            rev,
            package_id,
            output,
        } => {
            let output = output.unwrap_or_else(|| PathBuf::from(&name));
            project::create(&output, &name, &rev, package_id.as_deref())?;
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
