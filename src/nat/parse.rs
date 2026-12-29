use super::{Ipv4Net, MARK, TAG};
use anyhow::{Context, Result, ensure};

// Bind values to their flags so a comment like "-j" or "!" stays opaque.
// Keep all other tokens: extra matches change a managed rule's meaning.
#[derive(Eq, Hash, PartialEq)]
pub(super) struct Rule(Vec<(String, String)>);

impl Rule {
    pub fn parse(line: &str) -> Option<Self> {
        let mut words = shlex::split(line)?.into_iter();
        if words.next()? != "-A" || words.next()? != "POSTROUTING" {
            return None;
        }
        let first = words.as_slice().first()?;
        if !(first.starts_with('-') || first == "!") {
            return None;
        }
        let mut args = Vec::new();
        while let Some(flag) = words.next() {
            let value = match flag.as_str() {
                "--mark" => normalize_mark(words.next()?),
                "-s" | "-d" => network(&words.next()?)?.to_string(),
                "-o" | "-j" | "-m" | "--comment" => words.next()?,
                _ => String::new(),
            };
            // A missing argument must not swallow the ownership marker.
            if flag != "--comment" && value == "--comment" {
                return None;
            }
            args.push((flag, value));
        }
        Some(Self(args))
    }

    pub fn option(&self, flag: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(key, _)| key == flag)
            .map(|(_, value)| value.as_str())
    }

    pub fn tagged(&self) -> bool {
        self.0.iter().any(|(key, value)| {
            (key == "--comment" && value == TAG) || key.strip_prefix("--comment=") == Some(TAG)
        })
    }

    fn negated(&self, flag: &str) -> bool {
        self.0
            .windows(2)
            .any(|pair| pair[0].0 == "!" && pair[1].0 == flag)
    }

    pub fn barrier(&self) -> Option<&'static str> {
        // Traffic explicitly marked for kube-proxy MASQ never matches our RETURN.
        if self.option("--mark") == Some(MARK) && !self.negated("--mark") {
            return None;
        }
        match self.option("-j")? {
            "ts-postrouting" => Some("ts-postrouting"),
            "FLANNEL-POSTRTG" => Some("FLANNEL-POSTRTG"),
            "MASQUERADE" => Some("MASQUERADE"),
            "SNAT" => Some("SNAT"),
            _ => None,
        }
    }

    pub fn applies_to(&self, rule: &Rule) -> bool {
        ["-o", "-s", "-d"]
            .iter()
            .all(|flag| self.overlaps(rule, flag))
    }

    fn overlaps(&self, rule: &Rule, flag: &str) -> bool {
        let Some(filter) = self.option(flag) else {
            return true;
        };
        let Some(peer) = rule.option(flag) else {
            return false;
        };
        let negated = self.negated(flag);
        if flag == "-o" {
            return filter
                .strip_suffix('+')
                .map_or(peer == filter, |prefix| peer.starts_with(prefix))
                != negated;
        }
        let (Some(net), Some(pod)) = (network(filter), network(peer)) else {
            return false;
        };
        if negated {
            !net.contains(&pod)
        } else {
            net.contains(&pod) || pod.contains(&net)
        }
    }
}

fn network(s: &str) -> Option<Ipv4Net> {
    s.parse()
        .ok()
        .or_else(|| Ipv4Net::new(s.parse().ok()?, 32).ok())
}

fn normalize_mark(value: String) -> String {
    let kube = |s: &str| match s.strip_prefix("0x") {
        Some(hex) => u32::from_str_radix(hex, 16) == Ok(0x4000),
        None => s == "16384",
    };
    if let Some((mark, mask)) = value.split_once('/')
        && kube(mark)
        && kube(mask)
    {
        return MARK.into();
    }
    value
}

pub(super) fn observed(raw: &str, require_policy: bool) -> Result<Vec<(usize, Rule)>> {
    let mut rules = Vec::new();
    let mut policy = false;
    for (i, text) in raw.lines().enumerate() {
        let line = i + 1;
        if text.trim().is_empty() || text.trim_start().starts_with('#') {
            continue;
        }
        if text.trim_start().starts_with("-P") {
            ensure!(
                !policy
                    && rules.is_empty()
                    && text
                        .split_ascii_whitespace()
                        .eq(["-P", "POSTROUTING", "ACCEPT"]),
                "expected -P POSTROUTING ACCEPT on line {line}"
            );
            policy = true;
            continue;
        }
        let rule = Rule::parse(text)
            .with_context(|| format!("could not parse POSTROUTING line {line}"))?;
        ensure!(
            !rule.tagged() || !text.contains(['#', '\\', '\0', '\r']),
            "unsafe tagged rule on line {line}"
        );
        rules.push((line, rule));
    }
    ensure!(policy || !rules.is_empty(), "empty POSTROUTING observation");
    ensure!(!require_policy || policy, "missing -P POSTROUTING ACCEPT");
    Ok(rules)
}
