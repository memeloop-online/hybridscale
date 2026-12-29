use super::*;
use crate::Level::{Drift, Unknown};

const STATUS: &str = r#"{
    "Self":{"TailscaleIPs":["100.64.0.1"]},
    "Peer":{"key":{"Online":false,"TailscaleIPs":["fd00::2","100.64.0.2"],
                   "PrimaryRoutes":["10.2.0.0/24","fd00:2::/64"]}}
}"#;
const ROUTES: &str = r#"[
    {"dst":"default","dev":"eth0"},
    {"dst":"10.1.0.0/24","dev":"cni0"},
    {"dst":"10.2.0.0/24","dev":"tun0","table":52}
]"#;

fn topology() -> [Peer; 2] {
    [1, 2].map(|id| Peer {
        name: format!("node-{id}"),
        pod_cidr: format!("10.{id}.0.0/24").parse().unwrap(),
        tailnet_ip: Ipv4Addr::new(100, 64, 0, id),
    })
}

#[test]
fn offline_does_not_invalidate_observed_routes() {
    let peers = topology();
    assert!(
        inspect(
            &peers[0],
            &peers,
            "tun0",
            "cni0",
            Some(STATUS),
            Some(ROUTES)
        )
        .is_empty()
    );
}

#[test]
fn local_identity_requires_self_ipv4() {
    let [local, remote] = topology();
    local_identity(STATUS, &local).unwrap();
    assert!(local_identity(STATUS, &remote).is_err());
    for raw in ["{", "{}", r#"{"Self":{"TailscaleIPs":["fd00::1"]}}"#] {
        assert!(local_identity(raw, &local).is_err());
    }
}

#[test]
fn selection_requires_an_observed_ipv4_to_prove_drift() {
    let [_, peer] = topology();
    let owner = |raw: &str| selection(raw, &peer).unwrap();
    assert!(selection("{", &peer).is_err());
    assert_eq!(owner(STATUS), Some(true));
    assert_eq!(owner(&STATUS.replace("/24", "/16")), None);
    assert_eq!(
        owner(r#"{"Peer":{"key":{"Online":false,"TailscaleIPs":["100.64.0.2"]}}}"#),
        None
    );
    assert_eq!(
        owner(r#"{"Peer":{"key":{"PrimaryRoutes":["10.2.0.0/24"]}}}"#),
        None
    );
    assert_eq!(
        owner(&STATUS.replace("100.64.0.2", "100.64.0.3")),
        Some(false)
    );
    assert_eq!(
        owner(r#"{"Self":{"TailscaleIPs":["100.64.0.2"],"PrimaryRoutes":["10.2.0.0/24"]}}"#),
        Some(true)
    );
}

#[test]
fn exact_destinations_and_devices_matter() {
    let routes: Vec<Route> = serde_json::from_str(ROUTES).unwrap();
    let peers = topology();
    assert_eq!(
        destinations(&routes, peers[0].pod_cidr, "tun0"),
        Evidence::Contradicts
    );
    assert_eq!(
        destinations(&routes, peers[1].pod_cidr, "cni0"),
        Evidence::Contradicts
    );
    assert_eq!(
        destinations(&routes, "10.2.0.0/25".parse().unwrap(), "tun0"),
        Evidence::Contradicts
    );
}

#[test]
fn malformed_or_absent_inputs_are_independent() {
    let peers = topology();
    let audit = |status: Option<&str>, routes: Option<&str>| {
        inspect(&peers[0], &peers, "tun0", "cni0", status, routes)
            .into_iter()
            .map(|finding| finding.level)
            .collect::<Vec<_>>()
    };
    assert_eq!(audit(None, None), [Unknown, Unknown]);
    assert_eq!(audit(Some("{"), Some(ROUTES)), [Unknown]);
    assert_eq!(audit(Some(STATUS), Some("[{}]")), [Unknown]);
    assert_eq!(audit(None, Some("[]")), [Unknown, Drift, Drift]);
    assert_eq!(
        audit(
            Some(&STATUS.replace("100.64.0.1", "100.64.0.3")),
            Some(ROUTES)
        ),
        [Drift]
    );
}

#[test]
fn installed_tunnel_route_can_lose_to_another_table() {
    let peers = topology();
    let tables = r#"[
        {"dst":"10.1.0.0/24","dev":"cni0"},
        {"dst":"10.2.0.0/24","dev":"eth0","table":10},
        {"dst":"10.2.0.0/24","dev":"tun0","table":52}
    ]"#;
    assert!(
        inspect(
            &peers[0],
            &peers,
            "tun0",
            "cni0",
            Some(STATUS),
            Some(tables)
        )
        .is_empty()
    );
    let selected = r#"[{"dst":"10.2.0.1","from":"10.1.0.1","iif":"cni0","dev":"eth0","table":10}]"#;
    assert_eq!(
        inspect_selection(&peers[1], "tun0", Some(selected))
            .unwrap()
            .level,
        Drift
    );
}

#[test]
fn lookup_distinguishes_unreachable_from_unavailable() {
    let peers = topology();
    let check = |raw: Option<&str>| inspect_selection(&peers[1], "tun0", raw).map(|f| f.level);
    assert_eq!(check(Some(r#"[{"dev":"tun0"}]"#)), None);
    assert_eq!(check(Some(r#"[{"type":"unicast","dev":"tun0"}]"#)), None);
    assert_eq!(check(Some(r#"[{"type":"unreachable"}]"#)), Some(Drift));
    assert_eq!(
        check(Some(r#"[{"type":"blackhole","dev":"tun0"}]"#)),
        Some(Drift)
    );
    for raw in [
        None,
        Some("["),
        Some("[]"),
        Some("[{}]"),
        Some(r#"[{"dev":"tun0"},{"dev":"eth0"}]"#),
    ] {
        assert_eq!(check(raw), Some(Unknown));
    }
}
