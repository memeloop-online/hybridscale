use super::{Ipv4Net, Rule, body, compare, parse};
use anyhow::{Context, Result, ensure};
use std::collections::HashMap;
use std::fmt::Write;

fn desired_rule(text: &str) -> Result<(Rule, String)> {
    let rule = Rule::parse(text).context("invalid desired NAT rule")?;
    let src: Ipv4Net = rule.option("-s").context("missing source")?.parse()?;
    let dst: Ipv4Net = rule.option("-d").context("missing destination")?.parse()?;
    let out = rule.option("-o").context("missing interface")?;
    ensure!(
        src == src.trunc() && dst == dst.trunc() && !src.contains(&dst) && !dst.contains(&src),
        "expected disjoint canonical pod networks"
    );
    ensure!(
        (1..=15).contains(&out.len())
            && !out.starts_with('-')
            && !matches!(out, "." | "..")
            && out
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b)),
        "unsafe desired NAT interface"
    );
    // Require exactly expected() output, including the mark, tag and target.
    let spec = body(src, dst, out);
    ensure!(
        text == format!("-A POSTROUTING {spec}"),
        "unsupported desired NAT rule"
    );
    Ok((rule, spec))
}

/// Plan one `iptables-restore --noflush` transaction. Rebuilding the managed
/// set resets its counters only on drift; a clean observation needs no write.
pub fn plan(raw: &str, desired: &[String]) -> Result<Option<String>> {
    let observed = parse::observed(raw, true)?;
    let mut planned = Vec::new();
    let mut specs = Vec::new();
    for text in desired {
        let (rule, spec) = desired_rule(text)?;
        planned.push(rule);
        specs.push(spec);
    }
    let authorized: HashMap<_, _> = planned.iter().zip(&specs).collect();
    ensure!(
        authorized.len() == planned.len(),
        "duplicate desired NAT rule"
    );
    if compare(&observed, &planned).is_empty() {
        return Ok(None);
    }

    let mut transaction = String::from("*nat\n");
    for (line, rule) in &observed {
        if rule.tagged() {
            // v0.2 repairs authorized exceptions but cannot withdraw peers.
            let spec = authorized.get(rule).with_context(|| {
                format!("stale or unsupported tagged NAT rule on line {line}; refusing removal")
            })?;
            writeln!(transaction, "-D POSTROUTING {spec}")?;
        }
    }
    for spec in specs.iter().rev() {
        writeln!(transaction, "-I POSTROUTING 1 {spec}")?;
    }
    transaction.push_str("COMMIT\n");
    Ok(Some(transaction))
}
