//! Pure planning and inspection of the host's tagged POSTROUTING exceptions.
use crate::{Finding, Peer};
use ipnet::Ipv4Net;
use parse::Rule;
use std::collections::HashMap;

mod parse;
mod planner;
#[cfg(test)]
mod tests;

pub use planner::plan;

const TAG: &str = "k3s-pod-peer";
const MARK: &str = "0x4000/0x4000";

fn body(src: Ipv4Net, dst: Ipv4Net, out: &str) -> String {
    format!(
        "-s {src} -d {dst} -o {out} -m mark ! --mark {MARK} -m comment --comment {TAG} -j RETURN"
    )
}

pub fn expected(local: &Peer, peers: &[Peer], tunnel: &str, bridge: &str) -> Vec<String> {
    let mut remote: Vec<_> = peers
        .iter()
        .filter(|peer| peer.name != local.name)
        .map(|peer| peer.pod_cidr)
        .collect();
    remote.sort_unstable_by_key(Ipv4Net::network);

    let here = local.pod_cidr;
    let mut rules = Vec::with_capacity(2 * remote.len());
    for there in remote {
        for (src, dst, out) in [(here, there, tunnel), (there, here, bridge)] {
            rules.push(format!("-A POSTROUTING {}", body(src, dst, out)));
        }
    }
    rules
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
    match parse::observed(rules, false) {
        Ok(observed) => compare(&observed, &planned),
        Err(error) => vec![Finding::unknown("nat", error.to_string())],
    }
}

fn compare(observed: &[(usize, Rule)], planned: &[Rule]) -> Vec<Finding> {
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
        let Some(&i) = index.get(rule) else {
            if rule.tagged() {
                findings.push(at("stale or incorrect"));
            }
            if let Some(target) = rule.barrier() {
                barriers.push((rule, target));
            }
            continue;
        };
        if seen[i] {
            findings.push(at("duplicate"));
            continue;
        }
        seen[i] = true;
        if let Some((_, target)) = barriers.iter().find(|(prior, _)| prior.applies_to(rule)) {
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
