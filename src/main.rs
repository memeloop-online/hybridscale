use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use hybridscale::{Topology, boots, hat, routes};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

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
    /// Audit the local Linux host without changing network state.
    Boots {
        #[arg(long)]
        topology: PathBuf,
        #[arg(long)]
        node: String,
        #[arg(long, default_value = "tailscale0")]
        tunnel: String,
        #[arg(long, default_value = "cni0")]
        bridge: String,
    },
}

fn observe(program: &str, args: &[&str]) -> Option<String> {
    let result = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !result.status.success() || result.stdout.is_empty() {
        return None;
    }
    String::from_utf8(result.stdout).ok()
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

// Ask the kernel to select a route for a representative forwarded packet.
// Unlike a ping this only consults the local forwarding tables.
fn selections(report: &mut boots::Report, topology: &Topology, tunnel: &str, bridge: &str) {
    let Some(local) = topology.nodes.iter().find(|peer| peer.name == report.node) else {
        return;
    };
    let source = local.pod_cidr.hosts().nth(1);
    for peer in topology.nodes.iter().filter(|peer| peer.name != local.name) {
        let lookup = source
            .zip(peer.pod_cidr.hosts().next())
            .and_then(|(src, dst)| {
                observe(
                    "ip",
                    &[
                        "-j",
                        "-4",
                        "route",
                        "get",
                        &dst.to_string(),
                        "from",
                        &src.to_string(),
                        "iif",
                        bridge,
                    ],
                )
            });
        if let Some(finding) = routes::inspect_selection(peer, tunnel, lookup.as_deref()) {
            report.findings.push(finding);
        }
    }
}

fn main() -> Result<ExitCode> {
    match Cli::parse().command {
        Role::Hat { inventory, policy } => {
            let approved = serde_json::from_slice(&read(&policy)?).context("invalid policy")?;
            emit(&hat::compile(&read(&inventory)?, &approved)?)?;
            Ok(ExitCode::SUCCESS)
        }
        Role::Boots {
            topology,
            node,
            tunnel,
            bridge,
        } => {
            let topology = serde_json::from_slice(&read(&topology)?).context("invalid topology")?;
            let inputs = boots::Observations {
                status: observe("tailscale", &["status", "--json"]),
                routes: observe("ip", &["-j", "-4", "route", "show", "table", "all"]),
                nat: observe("iptables", &["-w", "5", "-t", "nat", "-S", "POSTROUTING"]),
            };
            let mut report = boots::audit(&topology, &node, &tunnel, &bridge, &inputs)?;
            selections(&mut report, &topology, &tunnel, &bridge);
            emit(&report)?;
            Ok(ExitCode::from(report.exit_code()))
        }
    }
}
