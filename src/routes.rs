//! Compare captured observations without querying or changing the host.
use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr};

use ipnet::{IpNet, Ipv4Net};
use serde::Deserialize;

use crate::{Finding, Peer};

#[derive(Deserialize)]
struct Status {
    #[serde(rename = "Self")]
    this: Option<Node>,
    #[serde(rename = "Peer")]
    peers: Option<BTreeMap<String, Node>>,
}

#[derive(Deserialize)]
struct Node {
    #[serde(rename = "TailscaleIPs")]
    ips: Option<Vec<IpAddr>>,
    #[serde(rename = "PrimaryRoutes")]
    primary: Option<Vec<IpNet>>,
    #[serde(rename = "Online")]
    online: Option<bool>,
    #[serde(rename = "Active")]
    active: Option<bool>,
    #[serde(rename = "CurAddr")]
    current: Option<String>,
    #[serde(rename = "PeerRelay")]
    peer_relay: Option<String>,
    #[serde(rename = "Relay")]
    relay: Option<String>,
}

#[derive(Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PathKind {
    Direct,
    Relay,
    PeerRelay,
    Offline,
    Unknown,
}

/// A recent peer path as reported by Tailscale, not a probe of packet delivery.
pub fn path(status: &str, peer: &Peer) -> anyhow::Result<PathKind> {
    let status: Status =
        serde_json::from_str(status).map_err(|_| anyhow::anyhow!("invalid Tailscale status"))?;
    let mut matches = status
        .peers
        .iter()
        .flat_map(|map| map.values())
        .filter(|node| identity(node, peer.tailnet_ip) == Evidence::Matches);
    let (Some(node), None) = (matches.next(), matches.next()) else {
        return Ok(PathKind::Unknown);
    };

    // Active reflects recent sends and may outlast a peer going offline.
    // Relay alone can be the home DERP even when the current path is direct.
    let present = |value: &Option<String>| value.as_ref().is_some_and(|s| !s.is_empty());
    Ok(if node.online == Some(false) {
        PathKind::Offline
    } else if node.active != Some(true) {
        PathKind::Unknown
    } else if present(&node.current) {
        PathKind::Direct
    } else if present(&node.peer_relay) {
        PathKind::PeerRelay
    } else if present(&node.relay) {
        PathKind::Relay
    } else {
        PathKind::Unknown
    })
}

#[derive(Debug, PartialEq)]
enum Evidence {
    Matches,
    Unknown,
    Contradicts,
}

fn identity(node: &Node, expected: Ipv4Addr) -> Evidence {
    // Online describes reachability, not the configured IP or route owner.
    let mut result = Evidence::Unknown;
    for ip in node.ips.iter().flatten() {
        if let IpAddr::V4(ip) = ip {
            if *ip == expected {
                return Evidence::Matches;
            }
            result = Evidence::Contradicts;
        }
    }
    result
}

/// Require the approved IPv4 on Self, not merely somewhere in the peer list.
pub fn local_identity(status: &str, local: &Peer) -> anyhow::Result<()> {
    let status: Status = serde_json::from_str(status)?;
    if let Some(finding) = status.identity_finding(local) {
        anyhow::bail!(finding.message);
    }
    Ok(())
}

/// Whether the exact primary route selects this peer. `None` is not a rejection.
pub fn selection(status: &str, peer: &Peer) -> anyhow::Result<Option<bool>> {
    let status: Status = serde_json::from_str(status)?;
    Ok(match status.owner(peer) {
        Evidence::Matches => Some(true),
        Evidence::Contradicts => Some(false),
        Evidence::Unknown => None,
    })
}

impl Status {
    fn owner(&self, peer: &Peer) -> Evidence {
        let nodes = self
            .this
            .iter()
            .chain(self.peers.iter().flat_map(|map| map.values()));
        let mut result = Evidence::Unknown;
        for node in nodes {
            if node
                .primary
                .iter()
                .flatten()
                .any(|net| *net == IpNet::V4(peer.pod_cidr))
            {
                match identity(node, peer.tailnet_ip) {
                    Evidence::Contradicts => return Evidence::Contradicts,
                    Evidence::Matches => result = Evidence::Matches,
                    Evidence::Unknown => {}
                }
            }
        }
        result
    }

    fn identity_finding(&self, local: &Peer) -> Option<Finding> {
        match self
            .this
            .as_ref()
            .map(|node| identity(node, local.tailnet_ip))
        {
            Some(Evidence::Matches) => None,
            Some(Evidence::Contradicts) => Some(Finding::drift(
                "route",
                format!(
                    "{}: Tailscale Self does not have {}",
                    local.name, local.tailnet_ip
                ),
            )),
            _ => Some(Finding::unknown(
                "route",
                format!("{}: Tailscale Self IPv4 unavailable", local.name),
            )),
        }
    }

    fn inspect(&self, local: &Peer, peers: &[Peer], findings: &mut Vec<Finding>) {
        findings.extend(self.identity_finding(local));

        // Self need not list the local CNI prefix as a selected primary route.
        for peer in peers {
            match self.owner(peer) {
                Evidence::Matches => {}
                Evidence::Contradicts => findings.push(Finding::drift(
                    "route",
                    format!(
                        "{}: primary route {} belongs to a different node than {}",
                        peer.name, peer.pod_cidr, peer.tailnet_ip
                    ),
                )),
                Evidence::Unknown if peer.name != local.name => findings.push(Finding::unknown(
                    "route",
                    format!(
                        "{}: primary route owner for {} unavailable",
                        peer.name, peer.pod_cidr
                    ),
                )),
                Evidence::Unknown => {}
            }
        }
    }
}

#[derive(Deserialize)]
struct Route {
    #[serde(deserialize_with = "destination")]
    dst: Ipv4Net,
    dev: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
}

fn destination<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Ipv4Net, D::Error> {
    let dst = String::deserialize(input)?;
    // iproute2 prints host routes without /32.
    match dst.as_str() {
        "default" => "0.0.0.0/0".parse(),
        prefix if prefix.contains('/') => prefix.parse(),
        host => format!("{host}/32").parse(),
    }
    .map_err(serde::de::Error::custom)
}

fn destinations(routes: &[Route], prefix: Ipv4Net, device: &str) -> Evidence {
    let mut result = Evidence::Contradicts;
    for route in routes {
        if route.dst == prefix && matches!(route.kind.as_deref(), None | Some("unicast")) {
            match route.dev.as_deref() {
                Some(dev) if dev == device => return Evidence::Matches,
                None | Some("") => result = Evidence::Unknown,
                _ => {}
            }
        }
    }
    result
}

/// `peers` is the complete approved topology, including `local`.
pub fn inspect(
    local: &Peer,
    peers: &[Peer],
    tunnel: &str,
    bridge: &str,
    status: Option<&str>,
    routes: Option<&str>,
) -> Vec<Finding> {
    let mut findings = Vec::new();
    match status.and_then(|raw| serde_json::from_str::<Status>(raw).ok()) {
        Some(status) => status.inspect(local, peers, &mut findings),
        None => findings.push(Finding::unknown(
            "route",
            "Tailscale status unavailable or invalid",
        )),
    }
    match routes.and_then(|raw| serde_json::from_str::<Vec<Route>>(raw).ok()) {
        Some(routes) => {
            for peer in peers {
                let device = if peer.name == local.name {
                    bridge
                } else {
                    tunnel
                };
                match destinations(&routes, peer.pod_cidr, device) {
                    Evidence::Matches => {}
                    Evidence::Unknown => findings.push(Finding::unknown(
                        "route",
                        format!(
                            "{}: cannot verify {} via {}",
                            peer.name, peer.pod_cidr, device
                        ),
                    )),
                    Evidence::Contradicts => findings.push(Finding::drift(
                        "route",
                        format!(
                            "{}: missing route for {} via {}",
                            peer.name, peer.pod_cidr, device
                        ),
                    )),
                }
            }
        }
        None => findings.push(Finding::unknown(
            "route",
            "Linux IPv4 routes unavailable or invalid",
        )),
    }
    findings
}

/// Check the kernel's forwarding decision, not just the routes installed in any table.
pub fn inspect_selection(peer: &Peer, tunnel: &str, lookup: Option<&str>) -> Option<Finding> {
    #[derive(Deserialize)]
    struct Selection {
        #[serde(rename = "type")]
        kind: Option<String>,
        dev: Option<String>,
    }

    let unavailable = || {
        Finding::unknown(
            "route",
            format!(
                "{}: cannot determine selected route for {}",
                peer.name, peer.pod_cidr
            ),
        )
    };
    let Some([route]) = lookup.and_then(|raw| serde_json::from_str::<[Selection; 1]>(raw).ok())
    else {
        return Some(unavailable());
    };
    // iproute2 normally omits the unicast type. Unreachable routes need no device.
    if matches!(route.kind.as_deref(), None | Some("unicast")) {
        match route.dev.as_deref() {
            None | Some("") => return Some(unavailable()),
            Some(dev) if dev == tunnel => return None,
            _ => {}
        }
    }
    Some(Finding::drift(
        "route",
        format!(
            "{}: lookup for {} did not select a unicast route via {}",
            peer.name, peer.pod_cidr, tunnel
        ),
    ))
}

#[cfg(test)]
mod tests;
