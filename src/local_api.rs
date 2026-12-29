//! Tailscale LocalAPI access for the active profile. The caller serializes writes.
use anyhow::{Context, Result, anyhow, ensure};
use ipnet::IpNet;
use serde::{Deserialize, Deserializer};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

const PREFS_URL: &str = "http://local-tailscaled.sock/localapi/v0/prefs";

pub struct LocalApi {
    socket: PathBuf,
}

#[derive(Deserialize)]
struct Prefs {
    #[serde(rename = "AdvertiseRoutes", deserialize_with = "route_list")]
    routes: Vec<IpNet>,
    #[serde(rename = "AppConnector", default)]
    connector: Connector,
}

#[derive(Deserialize, Default)]
struct Connector {
    #[serde(rename = "Advertise", default)]
    active: bool,
}

// Go encodes a nil []netip.Prefix as null. A missing field is not a nil slice.
fn route_list<'de, D: Deserializer<'de>>(input: D) -> Result<Vec<IpNet>, D::Error> {
    Ok(Option::<Vec<IpNet>>::deserialize(input)?.unwrap_or_default())
}

fn patch(routes: &[IpNet]) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec(&serde_json::json!({
        "AdvertiseRoutes": routes,
        "AdvertiseRoutesSet": true,
    }))?)
}

fn response(stdout: &[u8]) -> Result<Prefs> {
    let end = stdout
        .iter()
        .rposition(|&byte| byte == b'\n')
        .context("missing LocalAPI HTTP status")?;
    let body = &stdout[..end];
    let status = &stdout[end + 1..];
    ensure!(
        status.len() == 3 && status.iter().all(u8::is_ascii_digit),
        "invalid LocalAPI HTTP status"
    );
    ensure!(
        status == b"200",
        "LocalAPI prefs returned HTTP {}",
        String::from_utf8_lossy(status)
    );
    // Neither a daemon error body nor serde's offending value belongs in logs.
    serde_json::from_slice::<Prefs>(body)
        .map_err(|_| anyhow!("invalid LocalAPI prefs or missing AdvertiseRoutes"))
}

impl LocalApi {
    pub fn new(socket: PathBuf) -> Self {
        Self { socket }
    }

    pub fn advertised(&self) -> Result<Vec<IpNet>> {
        Ok(self.request(None)?.routes)
    }

    /// Replace the entire list, including any exit-node and unrelated prefixes.
    pub fn replace(&self, expected: &[IpNet], routes: &[IpNet]) -> Result<()> {
        let latest = self.request(None)?;
        // tailscaled clears learned connector routes on AdvertiseRoutesSet.
        ensure!(
            !latest.connector.active,
            "an active app connector manages advertisements"
        );
        ensure!(
            latest.routes == expected,
            "advertisements changed; refresh the plan"
        );
        self.request(Some(&patch(routes)?))
            .context("route update may have been applied; preview again")?;
        Ok(())
    }

    fn request(&self, body: Option<&[u8]>) -> Result<Prefs> {
        ensure!(
            !self.socket.as_os_str().is_empty(),
            "missing LocalAPI socket"
        );
        let mut curl = Command::new("curl");
        curl.args(["--disable", "--noproxy", "*", "--unix-socket"])
            .arg(&self.socket)
            .args([
                "--silent",
                "--proto",
                "=http",
                "--no-location",
                "--connect-timeout",
                "3",
                "--max-time",
                "10",
                "--header",
                "Host: local-tailscaled.sock",
                "--header",
                "Accept: application/json",
                "--write-out",
                "\n%{http_code}",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if body.is_some() {
            curl.args([
                "--request",
                "PATCH",
                "--header",
                "Content-Type: application/json",
                "--data-binary",
                "@-",
            ])
            .stdin(Stdio::piped());
        }
        let mut child = curl.arg(PREFS_URL).spawn().context("cannot start curl")?;
        let sent = body.map(|data| {
            child
                .stdin
                .take()
                .context("missing curl input")?
                .write_all(data)
                .context("cannot send LocalAPI preferences")
        });
        let output = child.wait_with_output().context("cannot wait for curl")?;
        ensure!(
            output.status.success(),
            "LocalAPI curl failed: {}",
            output.status
        );
        sent.transpose()?;
        response(&output.stdout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patch_preserves_all_prefixes_and_masks_only_routes() {
        let routes = response(
            b"{\"NoSNAT\":true,\"AdvertiseRoutes\":[\"10.2.0.0/24\",\"192.0.2.1/32\",\"0.0.0.0/0\",\"::/0\",\"2001:db8::/64\",\"2001:db8::1/128\"]}\n\n200",
        ).unwrap().routes;
        let payload: serde_json::Value = serde_json::from_slice(&patch(&routes).unwrap()).unwrap();
        assert_eq!(
            payload,
            serde_json::json!({
                "AdvertiseRoutes": ["10.2.0.0/24", "192.0.2.1/32", "0.0.0.0/0", "::/0",
                                    "2001:db8::/64", "2001:db8::1/128"],
                "AdvertiseRoutesSet": true,
            })
        );
    }

    #[test]
    fn only_explicit_empty_lists_or_null_mean_no_routes() {
        for value in ["[]", "null"] {
            let raw = format!("{{\"AdvertiseRoutes\":{value}}}\n200");
            assert!(response(raw.as_bytes()).unwrap().routes.is_empty());
        }
        for raw in [
            "{}\n200",
            "{\"AdvertiseRoutes\":[\"private\"]}\n200",
            "{\"AdvertiseRoutes\":[]}\n302",
            "private\n403",
            "private",
        ] {
            assert!(
                !response(raw.as_bytes())
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("private")
            );
        }
    }
}
