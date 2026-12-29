mod advertise;
mod delivery;
mod host;
mod local_api;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use hybridscale::hat;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Role,
}

#[derive(Subcommand)]
enum Role {
    /// Compile a trusted policy and a Kubernetes NodeList into a topology snapshot.
    Hat {
        #[arg(long)]
        inventory: PathBuf,
        #[arg(long)]
        policy: PathBuf,
    },
    /// Audit the local host or explicitly reconcile source preservation.
    Boots(host::Host),
    /// Preview or update the local Pod route, or inspect a peer's selection.
    Routes(advertise::Routes),
    /// Compile and sign a freshly fetched Kubernetes inventory.
    Publish(delivery::Publish),
    /// Verify a downloaded publication and promote it for offline use.
    Sync(delivery::Sync),
}

fn read(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).with_context(|| format!("cannot read {}", path.display()))
}

fn emit(value: &impl serde::Serialize) -> Result<()> {
    let mut out = io::stdout().lock();
    serde_json::to_writer_pretty(&mut out, value)?;
    writeln!(out)?;
    Ok(())
}

fn main() -> Result<ExitCode> {
    match Cli::parse().command {
        Role::Hat { inventory, policy } => {
            let approved = serde_json::from_slice(&read(&policy)?).context("invalid policy")?;
            emit(&hat::compile(&read(&inventory)?, &approved)?)?;
            Ok(ExitCode::SUCCESS)
        }
        Role::Boots(host) => host.run(),
        Role::Routes(routes) => routes.run(),
        Role::Publish(publish) => publish.run(),
        Role::Sync(sync) => sync.run(),
    }
}
