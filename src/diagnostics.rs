//! Operator observations for one directed Pod-to-Pod path.
use crate::{Finding, Peer};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub source_node: String,
    pub target_node: String,
    /// Administrative approval of the target's advertised Pod prefix.
    pub approved: Option<bool>,
    pub policy_permits: Option<bool>,
    pub observed_source: Option<Ipv4Addr>,
    pub expected_source: Option<Ipv4Addr>,
    /// Measured or reported path MTU in bytes, never inferred from a timeout.
    pub path_mtu: Option<u32>,
    /// Total IP packet length in bytes, including the IP header.
    pub packet_size: Option<u32>,
}

/// Missing evidence proves neither a fault nor successful delivery.
pub fn assess(evidence: &Evidence, local: &Peer, remote: &Peer) -> Result<Vec<Finding>> {
    ensure!(
        evidence.source_node == local.name,
        "expected evidence from {}",
        local.name
    );
    ensure!(
        evidence.target_node == remote.name,
        "expected evidence for {}",
        remote.name
    );
    if let Some(ip) = evidence.expected_source {
        ensure!(
            local.pod_cidr.contains(&ip),
            "expected source {ip} is outside {}",
            local.pod_cidr
        );
    }

    let path = format!("{} -> {}", local.name, remote.name);
    let mut findings = Vec::new();
    if evidence.approved == Some(false) {
        findings.push(Finding::drift("approval", format!(
            "{path}: route {} lacks administrative approval; review this prefix on {} in the control plane",
            remote.pod_cidr, remote.name
        )));
    }
    if evidence.policy_permits == Some(false) {
        findings.push(Finding::drift(
            "policy",
            format!(
                "{path}: policy denies this flow; review the applicable grants and network policies"
            ),
        ));
    }
    if let (Some(expected), Some(observed)) = (evidence.expected_source, evidence.observed_source)
        && observed != expected
    {
        findings.push(Finding::drift("source", format!(
            "{path}: observed source {observed} differs from expected {expected}; check proxies and NAT exception order on both hosts"
        )));
    }
    if let (Some(size), Some(mtu)) = (evidence.packet_size, evidence.path_mtu)
        && size > mtu
    {
        findings.push(Finding::drift("mtu", format!(
            "{path}: {size}-byte IP packet exceeds path MTU {mtu}; reduce packet size or review the Pod interface MTU"
        )));
    }
    Ok(findings)
}

#[cfg(test)]
mod tests;
