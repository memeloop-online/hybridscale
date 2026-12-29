use super::*;
use serde_json::json;

fn peer(name: &str, id: u8) -> Peer {
    Peer {
        name: name.into(),
        tailnet_ip: [100, 64, 0, id].into(),
        pod_cidr: format!("10.42.{id}.0/24").parse().unwrap(),
    }
}

fn check(fields: serde_json::Value) -> Result<Vec<Finding>> {
    let mut raw = json!({"source_node": "east", "target_node": "west"});
    for (key, value) in fields.as_object().unwrap() {
        raw[key.as_str()] = value.clone();
    }
    assess(
        &serde_json::from_value(raw)?,
        &peer("east", 1),
        &peer("west", 2),
    )
}

#[test]
fn reports_only_supported_faults_in_stable_order() {
    let findings = check(json!({
        "approved": false, "policy_permits": false,
        "expected_source": "10.42.1.7", "observed_source": "192.0.2.1",
        "packet_size": 1401, "path_mtu": 1400
    }))
    .unwrap();
    assert_eq!(
        findings.iter().map(|f| f.check).collect::<Vec<_>>(),
        ["approval", "policy", "source", "mtu"]
    );
    assert!(findings.iter().all(|f| f.level == crate::Level::Drift));
    assert!(findings[0].message.contains("10.42.2.0/24"));
    assert!(findings[2].message.contains("192.0.2.1"));
}

#[test]
fn missing_partial_and_matching_evidence_do_not_imply_faults() {
    for fields in [
        json!({}),
        json!({"approved": null, "observed_source": "192.0.2.1", "packet_size": 1500}),
        json!({"policy_permits": null, "expected_source": "10.42.1.7", "path_mtu": 1280}),
        json!({"approved": true, "policy_permits": true,
            "observed_source": "10.42.1.7", "expected_source": "10.42.1.7",
            "packet_size": 1280, "path_mtu": 1280}),
    ] {
        assert!(check(fields).unwrap().is_empty());
    }
}

#[test]
fn rejects_wrong_scope_or_schema() {
    for fields in [
        json!({"source_node": "west"}),
        json!({"target_node": "east"}),
        json!({"expected_source": "10.42.2.7"}),
        json!({"observed_source": "::1"}),
        json!({"approved": "false"}),
        json!({"timeout": true}),
    ] {
        assert!(check(fields).is_err());
    }
}
