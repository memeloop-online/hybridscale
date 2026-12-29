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
fn active_path_prefers_direct_then_peer_relay_over_home_derp() {
    let [_, peer] = topology();
    let mut status = serde_json::json!({"Peer": {
        "other": {"TailscaleIPs":["100.64.0.3"],"Online":false},
        "target": {
            "TailscaleIPs":["fd00::2","100.64.0.2"], "Online":true, "Active":true,
            "CurAddr":"192.0.2.1:1234", "PeerRelay":"192.0.2.2:5678:vni:7", "Relay":"test"
        }
    }});
    let check = |s: &serde_json::Value| path(&s.to_string(), &peer).unwrap();
    assert_eq!(check(&status), PathKind::Direct);
    status["Peer"]["target"]["CurAddr"] = "".into();
    assert_eq!(check(&status), PathKind::PeerRelay);
    assert_eq!(serde_json::to_value(check(&status)).unwrap(), "peer_relay");
    status["Peer"]["target"]["PeerRelay"] = "".into();
    assert_eq!(check(&status), PathKind::Relay);
    status["Peer"]["target"]["Relay"] = "".into();
    assert_eq!(check(&status), PathKind::Unknown);
}

#[test]
fn inactive_or_offline_peers_do_not_report_a_transport() {
    let [local, peer] = topology();
    assert_eq!(path(STATUS, &local).unwrap(), PathKind::Unknown);
    assert_eq!(path(STATUS, &peer).unwrap(), PathKind::Offline);
    for (fields, expected) in [
        (r#""Online":true,"Relay":"test""#, PathKind::Unknown),
        (
            r#""Online":true,"Active":false,"Relay":"test","TxBytes":42"#,
            PathKind::Unknown,
        ),
        (
            r#""Online":false,"Active":true,"CurAddr":"192.0.2.1:1234""#,
            PathKind::Offline,
        ),
    ] {
        let raw = STATUS.replace(r#""Online":false"#, fields);
        assert_eq!(path(&raw, &peer).unwrap(), expected);
    }
}

#[test]
fn path_needs_a_unique_remote_identity_and_valid_status() {
    let [_, peer] = topology();
    let ambiguous = r#"{"Peer":{
        "one":{"TailscaleIPs":["100.64.0.2"],"Online":false},
        "two":{"TailscaleIPs":["100.64.0.2"],"Active":true,"Relay":"test"}
    }}"#;
    for raw in [
        "{}",
        ambiguous,
        r#"{"Self":{"TailscaleIPs":["100.64.0.2"],"Online":false}}"#,
    ] {
        assert_eq!(path(raw, &peer).unwrap(), PathKind::Unknown);
    }
    assert!(path("{", &peer).is_err());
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
