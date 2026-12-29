use super::{Host, emit, observe};
use crate::read;
use anyhow::{Context, Result, ensure};
use hybridscale::{Topology, boots::Report, diagnostics, routes};
use serde::Deserialize;
use std::process::ExitCode;

fn interface_mtu(interface: &str) -> Option<u32> {
    #[derive(Deserialize)]
    struct Link {
        mtu: u32,
    }
    let result = observe("ip", &["-j", "link", "show", "dev", interface])?;
    let [link]: [Link; 1] = serde_json::from_str(&result).ok()?;
    Some(link.mtu)
}

impl Host {
    pub(super) fn diagnose(
        &self,
        target: &str,
        topology: &Topology,
        mut report: Report,
        status: Option<&str>,
    ) -> Result<ExitCode> {
        ensure!(target != self.node, "choose a remote peer");
        let member = |name: &str| {
            topology
                .nodes
                .iter()
                .find(|p| p.name == name)
                .with_context(|| format!("{name} is not in the approved topology"))
        };
        let peer = member(target)?;
        // A failed status observation is already recorded in the host report.
        let transport = status.and_then(|raw| routes::path(raw, peer).ok());
        let selected = status.and_then(|raw| routes::selection(raw, peer).ok().flatten());
        let evidence = if let Some(path) = &self.evidence {
            let value: diagnostics::Evidence = serde_json::from_slice(&read(path)?)?;
            report
                .findings
                .extend(diagnostics::assess(&value, member(&self.node)?, peer)?);
            Some(value)
        } else {
            None
        };
        emit(&serde_json::json!({
            "report": &report,
            "path": {
                "peer": target,
                "selected": selected,
                "peer_transport": transport,
                "tunnel_mtu": interface_mtu(&self.tunnel),
                "bridge_mtu": interface_mtu(&self.bridge),
            },
            "evidence": evidence
        }))?;
        Ok(report.exit_code().into())
    }
}
