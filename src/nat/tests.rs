use super::*;

fn peer(id: u8) -> Peer {
    Peer {
        name: format!("node-{id}"),
        tailnet_ip: [100, 64, 0, id].into(),
        pod_cidr: format!("10.90.{id}.0/24").parse().unwrap(),
    }
}

fn pair() -> Vec<String> {
    expected(&peer(1), &[peer(1), peer(2)], "tun9", "br9")
}

const POLICY: &str = "-P POSTROUTING ACCEPT";

fn insert(rule: &str) -> String {
    rule.replacen("-A POSTROUTING", "-I POSTROUTING 1", 1)
}

fn delete(rule: &str) -> String {
    rule.replacen("-A", "-D", 1)
}

#[test]
fn missing_rules_trigger_ordered_refresh_without_touching_egress() {
    let rules = pair();
    let raw = "-P POSTROUTING ACCEPT\n-A POSTROUTING -o wan0 -j MASQUERADE";
    assert_eq!(
        plan(raw, &rules).unwrap().unwrap(),
        format!(
            "*nat\n{}\n{}\nCOMMIT\n",
            insert(&rules[1]),
            insert(&rules[0])
        )
    );
    let partial = format!("{raw}\n{}\n-A POSTROUTING -j ts-postrouting", rules[0]);
    assert_eq!(
        plan(&partial, &rules).unwrap().unwrap(),
        format!(
            "*nat\n{}\n{}\n{}\nCOMMIT\n",
            delete(&rules[0]),
            insert(&rules[1]),
            insert(&rules[0])
        )
    );
}

#[test]
fn stale_exceptions_block_refresh_even_when_all_desired_rules_are_present() {
    let rules = pair();
    let stale = rules[0].replace("tun9", "tun8");
    let raw = format!("{POLICY}\n{stale}\n{}", rules.join("\n"));
    assert!(plan(&raw, &rules).is_err());
    assert!(plan(&raw, &[]).is_err());
    assert_eq!(plan(POLICY, &[]).unwrap(), None);
}

#[test]
fn deletes_every_duplicate_by_canonical_spec_and_reinserts_once() {
    let rules = pair();
    let raw = format!(
        "{POLICY}\n{}\n-A POSTROUTING -o tun9 -j MASQUERADE\n{}",
        rules[0]
            .replace(TAG, "'k3s-pod-peer'")
            .replace("0x4000", "16384"),
        rules.join("\n")
    );
    let drop = delete(&rules[0]);
    assert_eq!(
        plan(&raw, &rules).unwrap().unwrap(),
        format!(
            "*nat\n{drop}\n{drop}\n{}\n{}\n{}\nCOMMIT\n",
            delete(&rules[1]),
            insert(&rules[1]),
            insert(&rules[0])
        )
    );
}

#[test]
fn repairs_reordered_set_at_position_one() {
    let rules = pair();
    let raw = format!("{POLICY}\n{}\n{}", rules[1], rules[0]);
    assert_eq!(
        plan(&raw, &rules).unwrap().unwrap(),
        format!(
            "*nat\n{}\n{}\n{}\n{}\nCOMMIT\n",
            delete(&rules[1]),
            delete(&rules[0]),
            insert(&rules[1]),
            insert(&rules[0])
        )
    );
}

#[test]
fn refuses_unsupported_tags_and_unsafe_inputs_without_echoing_them() {
    let rules = pair();
    for (from, to) in [
        ("! --mark", "--mark"),
        ("/0x4000", "/0xffff"),
        ("RETURN", "MASQUERADE"),
        ("RETURN", "RETURN -p udp"),
        ("10.90.1.0/24", "10.90.1.1/24"),
        ("10.90.1.0/24", "0.0.0.0/0"),
        ("tun9", "tun+"),
        ("tun9", "-F"),
        ("tun9", "'private value'"),
        ("tun9", "private;cmd"),
        ("tun9", "private\nCOMMIT"),
        ("--comment ", "--comment="),
        ("-m comment --comment", "-m --comment"),
        ("--comment", "--comment other -m comment --comment"),
    ] {
        let bad = rules[0].replace(from, to);
        let error = plan(&format!("{POLICY}\n{bad}"), &rules).unwrap_err();
        assert!(!error.to_string().contains("private"));
        assert!(plan("-P POSTROUTING ACCEPT", &[bad]).is_err());
    }
    let unsafe_output = expected(&peer(1), &[peer(2)], "'tun9'", "br9");
    assert!(plan("-P POSTROUTING ACCEPT", &unsafe_output).is_err());
    assert!(
        plan(
            "-P POSTROUTING ACCEPT",
            &[rules[0].clone(), rules[0].clone()]
        )
        .is_err()
    );
}

#[test]
fn pairs_follow_numeric_network_order() {
    let rules = expected(&peer(1), &[peer(10), peer(1), peer(2)], "tun9", "br9");
    let tail = "-m mark ! --mark 0x4000/0x4000 -m comment --comment k3s-pod-peer -j RETURN";
    assert_eq!(
        rules,
        [
            format!("-A POSTROUTING -s 10.90.1.0/24 -d 10.90.2.0/24 -o tun9 {tail}"),
            format!("-A POSTROUTING -s 10.90.2.0/24 -d 10.90.1.0/24 -o br9 {tail}"),
            format!("-A POSTROUTING -s 10.90.1.0/24 -d 10.90.10.0/24 -o tun9 {tail}"),
            format!("-A POSTROUTING -s 10.90.10.0/24 -d 10.90.1.0/24 -o br9 {tail}"),
        ]
    );
}

#[test]
fn ignores_unrelated_rules_and_presentation() {
    let rules = pair();
    let text = format!(
        "-P POSTROUTING ACCEPT\n\
         -A POSTROUTING -m comment --comment \"unrelated -j ts-postrouting\" -j OTHER\n\
         -A POSTROUTING -s 192.0.2.0/24 -j MASQUERADE\n\
         -A POSTROUTING -m mark --mark 0x4000/0x4000 -j MASQUERADE\n\
         -A POSTROUTING -o wan0 -j MASQUERADE\n\
         -A POSTROUTING -o wan0 -j SNAT --to-source 192.0.2.1\n\
         -A POSTROUTING -m mark --mark 16384/16384 -j SNAT --to-source 192.0.2.2\n\
         {}\n{}\n-A POSTROUTING -j FLANNEL-POSTRTG",
        rules[0].replace(TAG, "'k3s-pod-peer'").replace(' ', "\t "),
        rules[1]
            .replace(TAG, "\"k3s-pod-peer\"")
            .replace("0x4000", "16384")
    );
    assert!(inspect(&text, &rules).is_empty());
    assert_eq!(plan(&text, &rules).unwrap(), None);
}

#[test]
fn planning_requires_accept_and_drop_is_unknown_even_with_matching_rules() {
    let rules = pair();
    let raw = rules.join("\n");
    assert!(inspect(&raw, &rules).is_empty());
    assert!(plan(&raw, &rules).is_err());
    let drop = format!("-P POSTROUTING DROP\n{raw}");
    assert_eq!(inspect(&drop, &rules)[0].level, crate::Level::Unknown);
    assert!(plan(&drop, &rules).is_err());
    assert!(plan(&format!("{POLICY}\n{POLICY}"), &rules).is_err());
}

#[test]
fn detects_each_priority_boundary() {
    let rules = pair();
    for jump in [
        "-j ts-postrouting",
        "-m comment --comment \"general flannel\" -j FLANNEL-POSTRTG",
        "-s 10.90.0.0/16 -o br9 -j MASQUERADE",
        "-o br9 -j SNAT --to-source 192.0.2.1",
        "-j MASQUERADE",
    ] {
        let text = format!(
            "{POLICY}\n{}\n-A POSTROUTING {jump}\n{}",
            rules[0], rules[1]
        );
        let problems = inspect(&text, &rules);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].message.contains("late"));
        assert_eq!(
            plan(&text, &rules).unwrap().unwrap(),
            format!(
                "*nat\n{}\n{}\n{}\n{}\nCOMMIT\n",
                delete(&rules[0]),
                delete(&rules[1]),
                insert(&rules[1]),
                insert(&rules[0])
            )
        );
    }
}

#[test]
fn priority_is_scoped_to_each_direction() {
    let rules = pair();
    for scope in ["-o tun9", "-s 10.90.1.0/24", "-d 10.90.2.0/24", "! -o br9"] {
        let jump = format!("-A POSTROUTING {scope} -j MASQUERADE");
        let between = format!("{}\n{jump}\n{}", rules[0], rules[1]);
        assert!(inspect(&between, &rules).is_empty());
        assert_eq!(plan(&format!("{POLICY}\n{between}"), &rules).unwrap(), None);
        let before = format!("{jump}\n{}", rules.join("\n"));
        let problems = inspect(&before, &rules);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].message.contains("late"));
        assert!(problems[0].message.contains("line 2"));
        let repair = plan(&format!("{POLICY}\n{before}"), &rules)
            .unwrap()
            .unwrap();
        assert!(repair.contains("br9"));
        assert!(!repair.contains("MASQUERADE"));
    }
}

#[test]
fn standalone_comment_flags_cannot_hide_a_jump_or_negate_its_scope() {
    let rules = pair();
    for comment in ["-j", "-o", "!", "--mark", "--comment"] {
        let text = format!(
            "-A POSTROUTING -m comment --comment '{comment}' -o tun9 -j MASQUERADE\n{}",
            rules.join("\n")
        );
        let problems = inspect(&text, &rules);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].message.contains("line 2"));
    }
}

#[test]
fn unreadable_observations_are_not_drift_or_success() {
    for text in [
        "",
        "  \n",
        "not iptables",
        "-A POSTROUTING -j",
        "-A POSTROUTING --comment 'private",
    ] {
        let problems = inspect(text, &[]);
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].level, crate::Level::Unknown);
        assert!(!problems[0].message.contains("private"));
        assert!(plan(text, &[]).is_err());
    }
    let rules = pair();
    let partial = format!("{}\ninvalid", rules[0]);
    assert_eq!(inspect(&partial, &rules)[0].level, crate::Level::Unknown);
    assert!(plan(&partial, &rules).is_err());
    assert_eq!(
        inspect("-P POSTROUTING ACCEPT", &rules)[0].level,
        crate::Level::Drift
    );
}

#[test]
fn incorrect_exceptions_do_not_satisfy_the_plan() {
    let rules = pair();
    for (from, to) in [
        ("10.90.1", "10.90.3"),
        ("10.90.2", "10.90.4"),
        ("tun9", "br9"),
        ("! --mark", "--mark"),
        ("0x4000/", "0x2000/"),
        ("/0x4000", "/0xffff"),
        ("RETURN", "ACCEPT"),
        (TAG, "another-owner"),
    ] {
        let text = format!("{}\n{}", rules[0].replace(from, to), rules[1]);
        let problems = inspect(&text, &rules);
        assert!(problems.iter().any(|p| p.message.contains("missing")));
        assert_eq!(problems.len(), if from == TAG { 1 } else { 2 });
    }
}

#[test]
fn reports_stale_duplicate_and_reordered_without_dumping_lines() {
    let rules = pair();
    let text = format!(
        "{}\n{}\n{}\n{}",
        rules[1],
        rules[0],
        rules[0],
        rules[1].replace("br9", "private-interface")
    );
    let problems = inspect(&text, &rules);
    assert_eq!(problems.len(), 3);
    for (finding, reason) in problems.iter().zip(["out-of-order", "duplicate", "stale"]) {
        assert!(finding.message.contains(reason));
        assert!(!finding.message.contains("private-interface"));
    }
    assert_eq!(inspect(&rules[0], &[]).len(), 1);
}
