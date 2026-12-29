use crate::{delivery, emit};
use anyhow::{Context, Result, ensure};
use clap::Args;
use hybridscale::{Level, Topology, boots, nat, routes};
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};

mod diagnosis;

#[derive(Args)]
pub struct Host {
    #[arg(long)]
    topology: PathBuf,
    #[arg(long)]
    node: String,
    #[arg(long, default_value = "tailscale0")]
    tunnel: String,
    #[arg(long, default_value = "cni0")]
    bridge: String,
    /// Show the proposed NAT transaction without writing it.
    #[arg(long, conflicts_with = "apply")]
    plan: bool,
    /// Reconcile owned IPv4 POSTROUTING exceptions and verify the result.
    #[arg(long)]
    apply: bool,
    /// Include observed transport and route selection for one approved peer.
    #[arg(long, value_name = "PEER", conflicts_with_all = ["plan", "apply"])]
    diagnose: Option<String>,
    /// Optional operator measurements for this directed path.
    #[arg(long, requires = "diagnose")]
    evidence: Option<PathBuf>,
}

pub(crate) fn observe(program: &str, args: &[&str]) -> Option<String> {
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

pub(crate) fn lock(path: &std::path::Path) -> Result<File> {
    let file = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    file.try_lock()
        .context("cannot take the Hybridscale writer lock")?;
    Ok(file)
}

fn commit(transaction: &str) -> Result<()> {
    let mut child = Command::new("iptables-restore")
        .args(["--wait", "5", "--noflush"])
        .stdin(Stdio::piped())
        .spawn()?;
    let sent = child
        .stdin
        .take()
        .context("no iptables-restore input")?
        .write_all(transaction.as_bytes());
    let result = child.wait()?;
    sent?;
    ensure!(result.success(), "iptables-restore failed: {result}");
    Ok(())
}

impl Host {
    fn inspect(&self, topology: &Topology) -> Result<(boots::Report, boots::Observations)> {
        let inputs = boots::Observations {
            status: observe("tailscale", &["status", "--json"]),
            routes: observe("ip", &["-j", "-4", "route", "show", "table", "all"]),
            nat: observe("iptables", &["-w", "5", "-t", "nat", "-S", "POSTROUTING"]),
        };
        let mut report = boots::audit(topology, &self.node, &self.tunnel, &self.bridge, &inputs)?;
        selections(&mut report, topology, &self.tunnel, &self.bridge);
        Ok((report, inputs))
    }

    pub fn run(self) -> Result<ExitCode> {
        let _writer = self
            .apply
            .then(|| lock("/run/hybridscale.lock".as_ref()))
            .transpose()?;
        let topology = delivery::topology(&self.topology)?;
        let (mut report, inputs) = self.inspect(&topology)?;
        if let Some(name) = &self.diagnose {
            return self.diagnose(name, &topology, report, inputs.status.as_deref());
        }
        let eligible = report
            .findings
            .iter()
            .all(|finding| finding.check == "nat" && finding.level == Level::Drift);
        let transaction = if (self.plan || self.apply) && eligible {
            let local = topology
                .nodes
                .iter()
                .find(|n| n.name == self.node)
                .context("missing local node")?;
            let desired = nat::expected(local, &topology.nodes, &self.tunnel, &self.bridge);
            nat::plan(&inputs.nat.context("missing NAT table")?, &desired)?
        } else {
            None
        };
        if self.plan {
            emit(&serde_json::json!({"report": &report, "transaction": transaction}))?;
            return Ok(report.exit_code().into());
        }
        if let Some(changes) = transaction {
            commit(&changes)?;
            report = self.inspect(&topology)?.0;
        }
        emit(&report)?;
        Ok(report.exit_code().into())
    }
}
