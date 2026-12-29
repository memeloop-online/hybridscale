use super::{Publication, host};
use anyhow::{Result, ensure};
use std::fs::{self, File};
use std::io::ErrorKind;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

fn newer(next: &Publication, previous: &Publication) -> Result<bool> {
    ensure!(
        next.cluster == previous.cluster,
        "store belongs to another cluster"
    );
    ensure!(next.issued_at >= previous.issued_at, "older publication");
    if next.issued_at == previous.issued_at {
        ensure!(
            next == previous,
            "conflicting publications at the same time"
        );
        return Ok(false);
    }
    Ok(true)
}

pub fn install(path: &Path, next: &Publication) -> Result<bool> {
    let parent = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let _lock = host::lock(&parent.join(".hybridscale-sync.lock"))?;
    match fs::read(path) {
        Ok(bytes) => {
            if !newer(next, &serde_json::from_slice(&bytes)?)? {
                return Ok(false);
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let temp = parent.join(format!(".hybridscale-{}.new", std::process::id()));
    let file = File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&temp)?;
    let result = (|| -> Result<()> {
        serde_json::to_writer(&file, next)?;
        file.sync_all()?;
        // Identity lookup and durable write can outlive a short publication window.
        ensure!(
            (next.issued_at..next.expires_at)
                .contains(&super::seconds(std::time::SystemTime::now())?),
            "publication outside its validity window at installation"
        );
        fs::rename(&temp, path)?;
        File::open(parent)?.sync_all()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result.map(|_| true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hybridscale::Topology;

    #[test]
    fn only_newer_inventory_can_replace_cached_content() {
        let sample = |issued_at| Publication {
            cluster: "demo".into(),
            issued_at,
            expires_at: 300,
            topology: Topology {
                schema: 1,
                nodes: vec![],
            },
        };
        let old = sample(100);
        let mut next = sample(200);
        assert!(newer(&next, &old).unwrap());
        assert!(!newer(&old, &old).unwrap());
        assert!(newer(&old, &next).is_err());
        next.issued_at = 100;
        next.expires_at = 400;
        assert!(newer(&next, &old).is_err());
        next.cluster = "other".into();
        assert!(newer(&next, &old).is_err());
    }
}
