use crate::{emit, host, local_api::LocalApi, read};
use anyhow::{Context, Result, ensure};
use clap::Args;
use hybridscale::{Peer, Topology, routes};
use ipnet::{IpNet, Ipv4Net};
use serde_json::json;
use std::{collections::BTreeSet, path::PathBuf, process::ExitCode};

#[derive(Args)]
pub struct Routes {
    #[arg(long)]
    topology: PathBuf,
    /// Name of the host running this command.
    #[arg(long)]
    node: String,
    #[arg(long, default_value = "/var/run/tailscale/tailscaled.sock")]
    socket: PathBuf,
    /// Report which router is selected for this peer's subnet, without editing preferences.
    #[arg(long, conflicts_with_all = ["withdraw", "apply"])]
    observe: Option<String>,
    /// Withdraw exactly the local prefix from this approved snapshot.
    #[arg(long, value_name = "LOCAL_CIDR")]
    withdraw: Option<Ipv4Net>,
    /// Apply the previewed route intent to the local daemon.
    #[arg(long)]
    apply: bool,
}

fn member<'a>(topology: &'a Topology, name: &str) -> Result<&'a Peer> {
    topology
        .nodes
        .iter()
        .find(|p| p.name == name)
        .with_context(|| format!("{name} is not in the approved topology"))
}

fn same_set(left: &[IpNet], right: &[IpNet]) -> bool {
    left.iter().collect::<BTreeSet<_>>() == right.iter().collect::<BTreeSet<_>>()
}

impl Routes {
    fn status(&self, local: &Peer) -> Result<String> {
        let socket = self.socket.to_str().context("invalid socket path")?;
        let status = host::observe(
            "tailscale",
            &[&format!("--socket={socket}"), "status", "--json"],
        )
        .context("cannot observe Tailscale identity")?;
        routes::local_identity(&status, local)?;
        Ok(status)
    }

    pub fn run(self) -> Result<ExitCode> {
        let topology: Topology = serde_json::from_slice(&read(&self.topology)?)?;
        topology.validate()?;
        let local = member(&topology, &self.node)?;
        let _lock = self
            .apply
            .then(|| host::lock(&self.socket.with_file_name("hybridscale-routes.lock")))
            .transpose()?;
        let status = self.status(local)?;
        if let Some(name) = &self.observe {
            let peer = member(&topology, name)?;
            emit(&json!({
                "observer": self.node, "peer": name, "prefix": peer.pod_cidr,
                "selected": routes::selection(&status, peer)?
            }))?;
        } else {
            self.reconcile(local)?;
        }
        Ok(ExitCode::SUCCESS)
    }

    fn reconcile(&self, local: &Peer) -> Result<()> {
        let prefix = IpNet::V4(local.pod_cidr);
        ensure!(
            prefix.prefix_len() != 0,
            "a default route is not a Pod subnet"
        );
        if let Some(withdraw) = self.withdraw {
            ensure!(
                withdraw == local.pod_cidr,
                "withdrawal must match the approved local Pod CIDR"
            );
        }
        let api = LocalApi::new(self.socket.clone());
        let current = api.advertised()?;
        let advertised = current.contains(&prefix);
        let desired = self.withdraw.is_none();
        let change = advertised != desired;
        if change && self.apply {
            let mut next = current.clone();
            if desired {
                next.push(prefix);
            } else {
                next.retain(|p| p != &prefix);
            }
            // LocalAPI masks unrelated fields, but replaces the entire route list.
            self.status(local)?;
            api.replace(&current, &next)?;
            let readback = api
                .advertised()
                .context("route update sent; preview again to verify")?;
            ensure!(
                same_set(&readback, &next),
                "route readback differs from the plan; preview again"
            );
        }
        emit(&json!({
            "node": self.node, "prefix": prefix, "previously_advertised": advertised,
            "desired": desired, "changed": change && self.apply,
            "advertised": if self.apply { desired } else { advertised }
        }))
    }
}
