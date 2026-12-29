//! Pure planning and inspection of the host's tagged POSTROUTING exceptions.
use crate::{Finding, Peer};
use std::collections::HashMap;

const TAG: &str = "k3s-pod-peer";

pub fn expected(local: &Peer, peers: &[Peer], tunnel: &str, bridge: &str) -> Vec<String> {
    let mut remote: Vec<_> = peers
        .iter()
        .filter(|peer| peer.name != local.name)
        .map(|peer| peer.pod_cidr)
        .collect();
    remote.sort_unstable_by_key(ipnet::Ipv4Net::network);

    let here = local.pod_cidr;
    let mut rules = Vec::with_capacity(2 * remote.len());
    for there in remote {
        for (src, dst, out) in [(here, there, tunnel), (there, here, bridge)] {
            rules.push(format!(
                "-A POSTROUTING -s {src} -d {dst} -o {out} \
                 -m mark ! --mark 0x4000/0x4000 -m comment --comment {TAG} -j RETURN"
            ));
        }
    }
    rules
}

// Bind values to their flags so a comment like "-j" or "!" stays opaque.
// Keep other tokens too: additional matches change a managed rule's meaning.
#[derive(Eq, Hash, PartialEq)]
struct Rule(Vec<(String, String)>);

impl Rule {
    fn parse(line: &str) -> Option<Self> {
        let mut words = shlex::split(line)?.into_iter();
        let action = words.next()?;
        if words.next()? != "POSTROUTING" {
            return None;
        }
        if action == "-P" {
            let policy = words.next()?;
            return (matches!(policy.as_str(), "ACCEPT" | "DROP") && words.next().is_none())
                .then_some(Self(Vec::new()));
        }
        let first = words.as_slice().first()?;
        if action != "-A" || !(first.starts_with('-') || first == "!") {
            return None;
        }
        let mut args = Vec::new();
        while let Some(flag) = words.next() {
            let value = match flag.as_str() {
                "--mark" => normalize_mark(words.next()?),
                "-s" | "-d" | "-o" | "-j" | "-m" | "--comment" => words.next()?,
                _ => String::new(),
            };
            args.push((flag, value));
        }
        Some(Self(args))
    }

    fn option(&self, flag: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(key, _)| key == flag)
            .map(|(_, value)| value.as_str())
    }

    fn negated(&self, flag: &str) -> bool {
        self.0
            .windows(2)
            .any(|pair| pair[0].0 == "!" && pair[1].0 == flag)
    }
}

fn normalize_mark(value: String) -> String {
    if let Some((mark, mask)) = value.split_once('/')
        && is_kube_mark(mark)
        && is_kube_mark(mask)
    {
        return "0x4000/0x4000".into();
    }
    value
}

fn is_kube_mark(s: &str) -> bool {
    let number = match s.strip_prefix("0x") {
        Some(hex) => u32::from_str_radix(hex, 16),
        None => s.parse(),
    };
    number == Ok(0x4000)
}

fn overlaps(prior: &Rule, rule: &Rule, flag: &str) -> bool {
    let Some(filter) = prior.option(flag) else {
        return true;
    };
    let Some(peer) = rule.option(flag) else {
        return false;
    };
    let negated = prior.negated(flag);
    if flag == "-o" {
        return filter
            .strip_suffix('+')
            .map_or(peer == filter, |prefix| peer.starts_with(prefix))
            != negated;
    }
    let network = |s: &str| {
        s.parse::<ipnet::Ipv4Net>()
            .ok()
            .or_else(|| ipnet::Ipv4Net::new(s.parse().ok()?, 32).ok())
    };
    let (Some(net), Some(pod)) = (network(filter), network(peer)) else {
        return false;
    };
    if negated {
        !net.contains(&pod)
    } else {
        net.contains(&pod) || pod.contains(&net)
    }
}

fn barrier(rule: &Rule) -> Option<&'static str> {
    // Traffic explicitly marked for kube-proxy MASQ never matches our RETURN.
    if rule.option("--mark") == Some("0x4000/0x4000") && !rule.negated("--mark") {
        return None;
    }
    match rule.option("-j")? {
        "ts-postrouting" => Some("ts-postrouting"),
        "FLANNEL-POSTRTG" => Some("FLANNEL-POSTRTG"),
        "MASQUERADE" => Some("MASQUERADE"),
        _ => None,
    }
}

fn missing(rule: &Rule) -> Finding {
    let field = |flag| rule.option(flag).unwrap_or("?");
    Finding::drift(
        "nat",
        format!(
            "missing {TAG} RETURN from {} to {} via {}",
            field("-s"),
            field("-d"),
            field("-o")
        ),
    )
}

pub fn inspect(rules: &str, expected: &[String]) -> Vec<Finding> {
    let Some(planned) = expected
        .iter()
        .map(|line| Rule::parse(line))
        .collect::<Option<Vec<_>>>()
    else {
        return vec![Finding::unknown(
            "nat",
            "could not parse expected NAT rules",
        )];
    };
    let mut observed = Vec::new();
    for (line, text) in rules.lines().enumerate() {
        if text.trim().is_empty() || text.trim_start().starts_with('#') {
            continue;
        }
        let Some(rule) = Rule::parse(text) else {
            return vec![Finding::unknown(
                "nat",
                format!("could not parse POSTROUTING line {}", line + 1),
            )];
        };
        observed.push((line + 1, rule));
    }
    if observed.is_empty() {
        return vec![Finding::unknown("nat", "empty POSTROUTING observation")];
    }
    compare(observed, &planned)
}

fn compare(observed: Vec<(usize, Rule)>, planned: &[Rule]) -> Vec<Finding> {
    let index: HashMap<_, _> = planned
        .iter()
        .enumerate()
        .map(|(i, rule)| (rule, i))
        .collect();
    let mut seen = vec![false; planned.len()];
    let mut findings = Vec::new();
    let mut barriers = Vec::new();
    let mut next = 0;
    for (line, rule) in observed {
        let at =
            |problem: &str| Finding::drift("nat", format!("{problem} {TAG} rule on line {line}"));
        let Some(&i) = index.get(&rule) else {
            if rule.option("--comment") == Some(TAG) {
                findings.push(at("stale or incorrect"));
            }
            if let Some(target) = barrier(&rule) {
                barriers.push((rule, target));
            }
            continue;
        };
        if seen[i] {
            findings.push(at("duplicate"));
            continue;
        }
        seen[i] = true;
        if let Some((_, target)) = barriers.iter().find(|(prior, _)| {
            ["-o", "-s", "-d"]
                .iter()
                .all(|flag| overlaps(prior, &rule, flag))
        }) {
            findings.push(at(&format!("late (after {target})")));
        } else if i < next {
            findings.push(at("out-of-order"));
        }
        next = next.max(i + 1);
    }
    for (rule, found) in planned.iter().zip(seen) {
        if !found {
            findings.push(missing(rule));
        }
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(id: u8) -> Peer {
        Peer {
            name: format!("node-{id}"),
            tailnet_ip: [100, 64, 0, id].into(),
            pod_cidr: format!("10.90.{id}.0/24").parse().unwrap(),
        }
    }

    fn plan() -> Vec<String> {
        expected(&peer(1), &[peer(1), peer(2)], "tun9", "br9")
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
        let rules = plan();
        let text = format!(
            "-P POSTROUTING ACCEPT\n\
             -A POSTROUTING -m comment --comment \"unrelated -j ts-postrouting\" -j OTHER\n\
             -A POSTROUTING -s 192.0.2.0/24 -j MASQUERADE\n\
             -A POSTROUTING -m mark --mark 0x4000/0x4000 -j MASQUERADE\n\
             -A POSTROUTING -o wan0 -j MASQUERADE\n\
             {}\n{}\n-A POSTROUTING -j FLANNEL-POSTRTG",
            rules[0].replace(TAG, "'k3s-pod-peer'").replace(' ', "\t "),
            rules[1]
                .replace(TAG, "\"k3s-pod-peer\"")
                .replace("0x4000", "16384")
        );
        assert!(inspect(&text, &rules).is_empty());
    }

    #[test]
    fn detects_each_priority_boundary() {
        let rules = plan();
        for jump in [
            "-j ts-postrouting",
            "-m comment --comment \"general flannel\" -j FLANNEL-POSTRTG",
            "-s 10.90.0.0/16 -o br9 -j MASQUERADE",
            "-j MASQUERADE",
        ] {
            let text = format!("{}\n-A POSTROUTING {jump}\n{}", rules[0], rules[1]);
            let problems = inspect(&text, &rules);
            assert_eq!(problems.len(), 1);
            assert!(problems[0].message.contains("late"));
        }
    }

    #[test]
    fn priority_is_scoped_to_each_direction() {
        let rules = plan();
        for scope in ["-o tun9", "-s 10.90.1.0/24", "-d 10.90.2.0/24", "! -o br9"] {
            let jump = format!("-A POSTROUTING {scope} -j MASQUERADE");
            let between = format!("{}\n{jump}\n{}", rules[0], rules[1]);
            assert!(inspect(&between, &rules).is_empty());
            let before = format!("{jump}\n{}", rules.join("\n"));
            let problems = inspect(&before, &rules);
            assert_eq!(problems.len(), 1);
            assert!(problems[0].message.contains("late"));
            assert!(problems[0].message.contains("line 2"));
        }
    }

    #[test]
    fn standalone_comment_flags_cannot_hide_a_jump_or_negate_its_scope() {
        let rules = plan();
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
        }
        let rules = plan();
        let partial = format!("{}\ninvalid", rules[0]);
        assert_eq!(inspect(&partial, &rules)[0].level, crate::Level::Unknown);
        assert_eq!(
            inspect("-P POSTROUTING ACCEPT", &rules)[0].level,
            crate::Level::Drift
        );
    }

    #[test]
    fn incorrect_exceptions_do_not_satisfy_the_plan() {
        let rules = plan();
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
        let rules = plan();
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
}
