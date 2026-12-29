use crate::{Finding, Level, Topology, nat, routes};
use anyhow::{Context, Result};
use serde::Serialize;

/// Raw inputs stay in memory. Reports only contain the results of the checks.
pub struct Observations {
    pub status: Option<String>,
    pub routes: Option<String>,
    pub nat: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub node: String,
    pub peers: usize,
    pub findings: Vec<Finding>,
}

impl Report {
    pub fn exit_code(&self) -> u8 {
        if self.findings.iter().any(|f| f.level == Level::Unknown) {
            3
        } else if self.findings.is_empty() {
            0
        } else {
            2
        }
    }
}

pub fn audit(
    topology: &Topology,
    name: &str,
    tunnel: &str,
    bridge: &str,
    observed: &Observations,
) -> Result<Report> {
    topology.validate()?;
    let nodes = &topology.nodes;
    let local = nodes
        .iter()
        .find(|node| node.name == name)
        .context("local node not in the approved topology")?;
    let mut findings = routes::inspect(
        local,
        nodes,
        tunnel,
        bridge,
        observed.status.as_deref(),
        observed.routes.as_deref(),
    );
    match &observed.nat {
        Some(rules) => {
            let desired = nat::expected(local, nodes, tunnel, bridge);
            findings.extend(nat::inspect(rules, &desired));
        }
        None => findings.push(Finding::unknown(
            "nat",
            "could not read iptables POSTROUTING",
        )),
    }
    Ok(Report {
        node: name.to_owned(),
        peers: nodes.len() - 1,
        findings,
    })
}
