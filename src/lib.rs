//! A topology describes operator-approved peers, not every machine on the tailnet.

pub mod boots;
pub mod diagnostics;
pub mod hat;
pub mod nat;
pub mod publication;
pub mod routes;

use anyhow::{Result, ensure};
use ipnet::Ipv4Net;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::net::Ipv4Addr;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub pod_network: Ipv4Net,
    pub nodes: BTreeMap<String, Ipv4Addr>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Peer {
    pub name: String,
    pub tailnet_ip: Ipv4Addr,
    pub pod_cidr: Ipv4Net,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Topology {
    pub schema: u8,
    pub nodes: Vec<Peer>,
}

impl Topology {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.schema == 1,
            "unsupported topology schema {}",
            self.schema
        );
        ensure!(!self.nodes.is_empty(), "empty topology");
        let mut names = BTreeSet::new();
        let mut addresses = BTreeSet::new();
        let mut prefixes = Vec::with_capacity(self.nodes.len());
        for node in &self.nodes {
            ensure!(!node.name.trim().is_empty(), "empty node name");
            ensure!(names.insert(&node.name), "duplicate node {}", node.name);
            ensure!(
                addresses.insert(node.tailnet_ip),
                "duplicate tailnet IP {}",
                node.tailnet_ip
            );
            ensure!(
                node.pod_cidr == node.pod_cidr.trunc(),
                "non-canonical Pod CIDR for {}",
                node.name
            );
            prefixes.push(node.pod_cidr);
        }
        prefixes.sort_unstable_by_key(Ipv4Net::network);
        for pair in prefixes.windows(2) {
            ensure!(
                pair[0].broadcast() < pair[1].network(),
                "overlapping Pod CIDRs: {} and {}",
                pair[0],
                pair[1]
            );
        }
        Ok(())
    }
}

#[derive(Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Drift,
    Unknown,
}

#[derive(Debug, Eq, PartialEq, Serialize)]
pub struct Finding {
    pub level: Level,
    pub check: &'static str,
    pub message: String,
}

impl Finding {
    pub fn drift(check: &'static str, message: impl Into<String>) -> Self {
        Self {
            level: Level::Drift,
            check,
            message: message.into(),
        }
    }

    pub fn unknown(check: &'static str, message: impl Into<String>) -> Self {
        Self {
            level: Level::Unknown,
            check,
            message: message.into(),
        }
    }
}
