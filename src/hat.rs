use anyhow::{Context, Result, ensure};
use ipnet::{IpNet, Ipv4Net};
use serde::Deserialize;

use crate::{Peer, Policy, Topology};

#[derive(Deserialize)]
struct NodeList {
    #[serde(default)]
    metadata: ListMeta,
    items: Vec<Node>,
}

#[derive(Default, Deserialize)]
struct ListMeta {
    #[serde(rename = "continue", default)]
    next: String,
}

#[derive(Deserialize)]
struct Node {
    metadata: NodeMeta,
    #[serde(default)]
    spec: NodeSpec,
}

#[derive(Deserialize)]
struct NodeMeta {
    name: String,
}

#[derive(Default, Deserialize)]
struct NodeSpec {
    #[serde(rename = "podCIDR")]
    primary: Option<String>,
    #[serde(rename = "podCIDRs", default)]
    cidrs: Vec<String>,
}

impl NodeSpec {
    fn ipv4(&self) -> Result<Ipv4Net> {
        // Kubernetes commonly reports the primary prefix in both fields.
        let mut selected = None;
        for raw in self.primary.iter().chain(&self.cidrs) {
            if let IpNet::V4(net) = raw.parse().context("invalid pod CIDR")? {
                ensure!(
                    selected.is_none() || selected == Some(net),
                    "conflicting IPv4 pod CIDRs"
                );
                selected = Some(net);
            }
        }
        selected.context("missing IPv4 pod CIDR")
    }
}

/// Compile a complete snapshot. Only policy binds node names to tailnet IPs.
pub fn compile(nodes_json: &[u8], policy: &Policy) -> Result<Topology> {
    let list: NodeList = serde_json::from_slice(nodes_json).context("invalid NodeList")?;
    ensure!(list.metadata.next.is_empty(), "incomplete NodeList page");

    let mut nodes = Vec::new();
    for node in list.items {
        let name = node.metadata.name;
        let Some(&tailnet_ip) = policy.nodes.get(&name) else {
            continue;
        };
        let pod_cidr = node.spec.ipv4().with_context(|| format!("node {name}"))?;
        ensure!(
            policy.pod_network.contains(&pod_cidr),
            "node {name}: {pod_cidr} outside {}",
            policy.pod_network
        );
        nodes.push(Peer {
            name,
            pod_cidr,
            tailnet_ip,
        });
    }

    nodes.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    let topology = Topology { schema: 1, nodes };
    topology.validate()?;
    // After uniqueness validation, equal counts imply every approved node is present.
    ensure!(
        topology.nodes.len() == policy.nodes.len(),
        "NodeList is missing approved nodes"
    );
    Ok(topology)
}
