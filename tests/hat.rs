use hybridscale::{Policy, hat::compile};
use serde_json::{Value, json};

fn policy() -> Policy {
    Policy {
        nodes: [
            ("east".into(), "100.64.0.1".parse().unwrap()),
            ("west".into(), "100.64.0.2".parse().unwrap()),
        ]
        .into(),
        pod_network: "10.42.0.0/16".parse().unwrap(),
    }
}

fn inventory() -> Value {
    json!({
        "kind": "NodeList",
        "items": [
            {"metadata": {"name": "west", "labels": {"tailnet_ip": "100.64.0.9"}},
             "spec": {"podCIDR": "fd00::/64", "podCIDRs": ["fd00::/64", "10.42.2.0/24"]}},
            {"metadata": {"name": "unapproved"}},
            {"metadata": {"name": "east"}, "spec": {"podCIDR": "10.42.1.0/24"}}
        ]
    })
}

#[test]
fn binds_only_approved_nodes_in_name_order() {
    let policy = policy();
    let snapshot = compile(inventory().to_string().as_bytes(), &policy).unwrap();
    assert_eq!(snapshot.schema, 1);
    assert_eq!(snapshot.nodes.len(), 2);
    let east = &snapshot.nodes[0];
    let west = &snapshot.nodes[1];
    assert_eq!(east.name, "east");
    assert_eq!(east.pod_cidr.to_string(), "10.42.1.0/24");
    assert_eq!(west.name, "west");
    assert_eq!(west.pod_cidr.to_string(), "10.42.2.0/24");
    assert_eq!(west.tailnet_ip, policy.nodes["west"]);
}

#[test]
fn rejects_incomplete_inventory() {
    let mut list = inventory();
    list["metadata"] = json!({"continue": "next-page"});
    assert!(compile(list.to_string().as_bytes(), &policy()).is_err());

    let mut list = inventory();
    list["items"].as_array_mut().unwrap().pop();
    assert!(compile(list.to_string().as_bytes(), &policy()).is_err());
}

#[test]
fn rejects_unusable_or_unauthorized_prefixes() {
    for spec in [
        json!({}),
        json!({"podCIDRs": ["fd00::/64"]}),
        json!({"podCIDR": "invalid"}),
        json!({"podCIDR": "10.42.0.0/15"}),
        json!({"podCIDR": "10.42.2.0/25"}),
        json!({"podCIDR": "10.42.1.0/24", "podCIDRs": ["10.42.3.0/24"]}),
    ] {
        let mut list = inventory();
        list["items"][2]["spec"] = spec;
        assert!(
            compile(list.to_string().as_bytes(), &policy()).is_err(),
            "{list}"
        );
    }
}
