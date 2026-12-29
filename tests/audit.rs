use hybridscale::{Level, Topology, boots, nat};

fn topology() -> Topology {
    serde_json::from_str(
        r#"{"schema":1,"nodes":[
          {"name":"a","tailnet_ip":"100.64.0.1","pod_cidr":"10.1.0.0/24"},
          {"name":"b","tailnet_ip":"100.64.0.2","pod_cidr":"10.1.1.0/24"}
        ]}"#,
    )
    .unwrap()
}

#[test]
fn validates_snapshots_even_if_produced_outside_hat() {
    let mut input = topology();
    input.nodes[1].tailnet_ip = input.nodes[0].tailnet_ip;
    assert!(input.validate().is_err());
    input = topology();
    input.nodes[0].pod_cidr = "10.1.0.0/23".parse().unwrap();
    assert!(input.validate().is_err());
    input = topology();
    input.schema += 1;
    assert!(input.validate().is_err());
}

#[test]
fn clean_drift_and_incomplete_are_distinct() {
    let t = topology();
    let inspect = |obs: &boots::Observations| boots::audit(&t, "a", "ts0", "pods", obs).unwrap();
    let mut observations = boots::Observations {
        status: Some(
            r#"{
         "Self":{"TailscaleIPs":["100.64.0.1"]},
         "Peer":{"key":{"TailscaleIPs":["100.64.0.2"],"PrimaryRoutes":["10.1.1.0/24"]}}
        }"#
            .into(),
        ),
        routes: Some(
            r#"[{"dst":"10.1.0.0/24","dev":"pods"},{"dst":"10.1.1.0/24","dev":"ts0","table":52}]"#
                .into(),
        ),
        nat: Some(nat::expected(&t.nodes[0], &t.nodes, "ts0", "pods").join("\n")),
    };
    assert_eq!(inspect(&observations).exit_code(), 0);
    observations.nat = Some("-P POSTROUTING ACCEPT".into());
    assert_eq!(inspect(&observations).exit_code(), 2);
    observations.routes = None;
    let result = inspect(&observations);
    assert_eq!(result.exit_code(), 3);
    assert!(result.findings.iter().any(|f| f.level == Level::Drift));
    assert!(result.findings.iter().any(|f| f.level == Level::Unknown));
}
