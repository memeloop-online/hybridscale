#![cfg(unix)]

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::PathBuf;
use std::process::Command;

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn verified_delivery_preserves_the_last_good_store() {
    let dir = std::env::temp_dir().join(format!("hs-delivery-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let _cleanup = Scratch(dir.clone());
    let openssl = |args: &[&str]| {
        let status = Command::new("openssl")
            .current_dir(&dir)
            .args(args)
            .status()
            .unwrap();
        assert!(status.success());
    };
    for (sk, pk) in [("sk.pem", "pk.pem"), ("other.pem", "unknown.pem")] {
        openssl(&["genpkey", "-algorithm", "ED25519", "-out", sk]);
        openssl(&["pkey", "-in", sk, "-pubout", "-out", pk]);
    }

    let shim = dir.join("tailscale");
    fs::write(
        &shim,
        r#"#!/bin/sh
[ "$*" = "status --json" ] || exit 1
printf '{"Self":{"TailscaleIPs":["%s"]}}\n' "$SELF_IP"
"#,
    )
    .unwrap();
    fs::set_permissions(shim, fs::Permissions::from_mode(0o700)).unwrap();
    let cli = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_hybridscale"));
        cmd.current_dir(&dir).env("PATH", &dir);
        cmd
    };

    let policy = json!({"pod_network":"10.42.0.0/16",
        "nodes":{"east":"100.64.0.1","west":"100.64.0.2"}});
    let mut inventory = json!({"kind":"NodeList","items":[
        {"metadata":{"name":"east"},"spec":{"podCIDR":"10.42.1.0/24"}},
        {"metadata":{"name":"west"},"spec":{"podCIDR":"10.42.2.0/24"}}
    ]});
    fs::write(dir.join("policy.json"), policy.to_string()).unwrap();
    let publish = |nodes: &Value| {
        fs::write(dir.join("nodes.json"), nodes.to_string()).unwrap();
        cli()
            .args(["publish", "--inventory", "nodes.json"])
            .args(["--policy", "policy.json", "--cluster", "demo"])
            .args(["--signing-key", "sk.pem", "--ttl-seconds", "600"])
            .output()
            .unwrap()
    };
    let published = publish(&inventory);
    assert!(published.status.success(), "{published:?}");
    fs::write(dir.join("bundle"), &published.stdout).unwrap();

    let sync = |bundle: &str, cluster: &str, key: &str, ip: &str| {
        cli()
            .env("SELF_IP", ip)
            .args(["sync", "--bundle", bundle, "--cluster", cluster])
            .args(["--public-key", key, "--node", "east"])
            .args(["--store", "cache.json"])
            .output()
            .unwrap()
    };
    let east = "100.64.0.1";
    let store = || fs::read(dir.join("cache.json")).unwrap();
    let install = |changed: bool| {
        let result = sync("bundle", "demo", "pk.pem", east);
        assert!(result.status.success(), "{result:?}");
        let report: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(report["changed"], changed);
    };
    install(true);
    let saved = store();
    assert!(!saved.is_empty());
    install(false);
    assert_eq!(store(), saved);

    let mut altered: Value = serde_json::from_slice(&published.stdout).unwrap();
    let mut signature = STANDARD
        .decode(altered["signature"].as_str().unwrap())
        .unwrap();
    signature[0] ^= 1;
    altered["signature"] = json!(STANDARD.encode(signature));
    fs::write(dir.join("tampered"), altered.to_string()).unwrap();
    for (bundle, cluster, key, ip) in [
        ("tampered", "demo", "pk.pem", east),
        ("bundle", "demo", "unknown.pem", east),
        ("bundle", "other", "pk.pem", east),
        ("bundle", "demo", "pk.pem", "100.64.0.2"),
        ("missing", "demo", "pk.pem", east),
    ] {
        let result = sync(bundle, cluster, key, ip);
        assert!(!result.status.success(), "{bundle} {cluster} {key} {ip}");
        assert_eq!(store(), saved);
    }

    inventory["items"].as_array_mut().unwrap().pop();
    let partial = publish(&inventory);
    assert!(!partial.status.success());
    assert!(partial.stdout.is_empty());
    assert_eq!(store(), saved);
}
