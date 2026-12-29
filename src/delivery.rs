use crate::{emit, host, read};
use anyhow::{Context, Result, ensure};
use clap::Args;
use hybridscale::publication::{self, Publication};
use hybridscale::{Topology, hat, routes};
use serde::Deserialize;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

mod store;

// The local store is trusted like a manually installed Hat topology. A wire
// bundle is neither format and must go through `sync` first.
#[derive(Deserialize)]
#[serde(untagged)]
enum Installed {
    Plain(Topology),
    Verified(Publication),
}

pub fn topology(path: &Path) -> Result<Topology> {
    Ok(
        match serde_json::from_slice(&read(path)?).context("invalid local topology")? {
            Installed::Plain(topology) => topology,
            Installed::Verified(verified) => verified.topology,
        },
    )
}

fn seconds(time: SystemTime) -> Result<u64> {
    Ok(time.duration_since(UNIX_EPOCH)?.as_secs())
}

#[derive(Args)]
pub struct Publish {
    /// Fresh NodeList file; the file modification time is the collection time.
    #[arg(long)]
    inventory: PathBuf,
    #[arg(long)]
    policy: PathBuf,
    #[arg(long)]
    cluster: String,
    /// Ed25519 PKCS#8 private key file.
    #[arg(long)]
    signing_key: PathBuf,
    #[arg(long)]
    ttl_seconds: u64,
}

impl Publish {
    pub fn run(self) -> Result<ExitCode> {
        let mut file = File::open(&self.inventory)?;
        let issued_at = seconds(file.metadata()?.modified()?)?;
        let expires_at = issued_at
            .checked_add(self.ttl_seconds)
            .context("invalid expiry")?;
        ensure!(
            (issued_at..expires_at).contains(&seconds(SystemTime::now())?),
            "fetch a fresh inventory before publishing"
        );
        let mut inventory = Vec::new();
        file.read_to_end(&mut inventory)?;
        let policy = serde_json::from_slice(&read(&self.policy)?)?;
        let publication = Publication {
            cluster: self.cluster,
            issued_at,
            expires_at,
            topology: hat::compile(&inventory, &policy)?,
        };
        let key = std::fs::read_to_string(self.signing_key)?;
        let mut output = io::stdout().lock();
        output.write_all(&publication::sign(&publication, &key)?)?;
        output.flush()?;
        Ok(ExitCode::SUCCESS)
    }
}

#[derive(Args)]
pub struct Sync {
    /// Downloaded signed bundle, separate from the root-owned store.
    #[arg(long)]
    bundle: PathBuf,
    #[arg(long)]
    cluster: String,
    #[arg(long)]
    node: String,
    #[arg(long)]
    public_key: PathBuf,
    #[arg(long)]
    store: PathBuf,
}

impl Sync {
    pub fn run(self) -> Result<ExitCode> {
        let public_key = std::fs::read_to_string(self.public_key)?;
        let bundle = read(&self.bundle)?;
        let publication = publication::verify(
            &bundle,
            &public_key,
            &self.cluster,
            seconds(SystemTime::now())?,
        )?;
        let local = publication
            .topology
            .nodes
            .iter()
            .find(|p| p.name == self.node)
            .context("host missing from published inventory")?;
        let status = host::observe("tailscale", &["status", "--json"])
            .context("cannot identify local host")?;
        routes::local_identity(&status, local)?;
        let changed = store::install(&self.store, &publication)?;
        emit(&serde_json::json!({
            "changed": changed, "issued_at": publication.issued_at,
            "expires_at": publication.expires_at, "nodes": publication.topology.nodes.len()
        }))?;
        Ok(ExitCode::SUCCESS)
    }
}
