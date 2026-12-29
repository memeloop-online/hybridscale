#![cfg(unix)]

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{env, fs, thread};

const EAST: &str = "100.64.0.11";
const WEST: &str = "100.64.0.12";
const STABLE: (&str, &str) = (EAST, EAST);
const LOCAL: &str = "10.32.1.0/24";
const APPLY: &[&str] = &["--apply"];
const WITHDRAW: &[&str] = &["--withdraw", LOCAL, "--apply"];
const GET: Value = Value::Null;

// Record GETs and exact PATCH bodies independently of the scripted responses.
fn serve(listener: UnixListener, replies: Vec<Value>) -> Vec<Value> {
    let mut requests = Vec::new();
    let mut replies = replies.into_iter();
    for stream in listener.incoming() {
        let mut input = BufReader::new(stream.unwrap());
        let mut line = String::new();
        if input.read_line(&mut line).unwrap() == 0 {
            break; // Empty connection from the harness after the CLI exits.
        }
        let mut words = line.split_whitespace();
        let method = words.next().unwrap();
        assert_eq!(words.next(), Some("/localapi/v0/prefs"));
        let mut len = 0;
        for header in input.by_ref().lines() {
            let header = header.unwrap();
            if header.is_empty() {
                break;
            }
            let (name, value) = header.split_once(':').unwrap();
            if name.eq_ignore_ascii_case("content-length") {
                len = value.trim().parse().unwrap();
            }
        }
        requests.push(match method {
            "GET" => GET,
            "PATCH" => {
                let mut body = vec![0; len];
                input.read_exact(&mut body).unwrap();
                serde_json::from_slice(&body).unwrap()
            }
            _ => panic!("unexpected method: {method}"),
        });
        let body = replies.next().unwrap().to_string();
        write!(
            input.get_mut(),
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    }
    requests
}

// None expects refusal; otherwise check the reported change independently of intent.
fn run(
    identity: (&str, &str),
    args: &[&str],
    replies: Vec<Value>,
    changed: Option<bool>,
) -> Vec<Value> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = env::temp_dir().join(format!("hs-{}-{id}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let topology = json!({"schema":1,"nodes":[
        {"name":"east","tailnet_ip":EAST,"pod_cidr":LOCAL},
        {"name":"west","tailnet_ip":WEST,"pod_cidr":"10.32.2.0/24"}
    ]});
    fs::write(dir.join("nodes.json"), topology.to_string()).unwrap();
    let shim = dir.join("tailscale");
    fs::write(
        &shim,
        r#"#!/bin/sh
[ "$*" = "--socket=$SOCKET status --json" ] || exit 1
if [ -e seen ]; then SELF_IP=$NEXT_IP; fi
: >seen
printf '{"Self":{"TailscaleIPs":["%s"]}}\n' "$SELF_IP"
"#,
    )
    .unwrap();
    fs::set_permissions(shim, fs::Permissions::from_mode(0o700)).unwrap();
    let socket = dir.join("api.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let previous = replies
        .first()
        .and_then(|p| p["AdvertiseRoutes"].as_array())
        .is_some_and(|routes| routes.iter().any(|route| route == LOCAL));
    let server = thread::spawn(move || serve(listener, replies));
    let path = format!("{}:{}", dir.display(), env::var("PATH").unwrap());
    let output = Command::new(env!("CARGO_BIN_EXE_hybridscale"))
        .current_dir(&dir)
        .env("SELF_IP", identity.0)
        .env("NEXT_IP", identity.1)
        .env("SOCKET", &socket)
        .env("PATH", path)
        .args(["routes", "--topology", "nodes.json", "--node", "east"])
        .arg("--socket")
        .arg(&socket)
        .args(args)
        .output()
        .unwrap();
    let _ = UnixStream::connect(socket);
    fs::remove_dir_all(dir).unwrap();
    let requests = server.join().unwrap();
    assert_eq!(output.status.success(), changed.is_some(), "{output:?}");
    if let Some(changed) = changed {
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(result["prefix"], LOCAL);
        assert_eq!(result["changed"], changed);
        let desired = !args.contains(&"--withdraw");
        assert_eq!(result["desired"], desired);
        assert_eq!(result["previously_advertised"], previous);
        let advertised = if changed { desired } else { previous };
        assert_eq!(result["advertised"], advertised);
    }
    requests
}

fn prefs(routes: &[&str]) -> Value {
    json!({"AdvertiseRoutes":routes, "FuturePreference":true})
}

fn patch(routes: &[&str]) -> Value {
    json!({"AdvertiseRoutes":routes, "AdvertiseRoutesSet":true})
}

#[test]
fn plan_apply_repeat_and_withdraw_only_local() {
    let other = ["192.0.2.0/24", "2001:db8::/64", "0.0.0.0/0", "::/0"];
    let mut advertised = other.to_vec();
    advertised.push(LOCAL);
    for (args, before, after) in [
        (APPLY, other.as_slice(), advertised.as_slice()),
        (WITHDRAW, advertised.as_slice(), other.as_slice()),
    ] {
        let preview = &args[..args.len() - 1]; // Omit the trailing --apply.
        let calls = run(STABLE, preview, vec![prefs(before)], Some(false));
        assert_eq!(calls, [GET]);
        let replies = vec![prefs(before), prefs(before), prefs(after), prefs(after)];
        let calls = run(STABLE, args, replies, Some(true));
        assert_eq!(calls, [GET, GET, patch(after), GET]);
        assert_eq!(run(STABLE, args, vec![prefs(after)], Some(false)), [GET]);
    }
}

#[test]
fn concurrent_change_and_failed_verification() {
    let connector = json!({"AdvertiseRoutes":[], "AppConnector":{"Advertise":true}});
    assert_eq!(
        run(STABLE, APPLY, vec![prefs(&[]), connector], None),
        [GET, GET]
    );
    let changed = prefs(&["192.0.2.0/24"]);
    let calls = run(STABLE, APPLY, vec![prefs(&[]), changed], None);
    assert_eq!(calls, [GET, GET]);
    let replies = vec![prefs(&[]), prefs(&[]), prefs(&[LOCAL]), prefs(&[])];
    let calls = run(STABLE, APPLY, replies, None);
    assert_eq!(calls, [GET, GET, patch(&[LOCAL]), GET]);
}

#[test]
fn missing_list_wrong_identity_and_unapproved_withdrawal_never_patch() {
    let missing = json!({"FuturePreference":true});
    assert_eq!(run(STABLE, APPLY, vec![missing], None), [GET]);
    let empty = json!({"AdvertiseRoutes":null});
    assert_eq!(run(STABLE, &[], vec![empty], Some(false)), [GET]);
    assert!(run((WEST, WEST), APPLY, vec![], None).is_empty());
    assert_eq!(run((EAST, WEST), APPLY, vec![prefs(&[])], None), [GET]);
    for prefix in ["10.32.2.0/24", "10.32.1.1/24"] {
        let args = ["--withdraw", prefix, "--apply"];
        assert!(run(STABLE, &args, vec![], None).is_empty());
    }
}
