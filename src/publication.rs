//! Signed topology delivery. The caller supplies the trusted clock and tracks replay.
use anyhow::{Result, anyhow, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use ed25519_dalek::{
    Signature, Signer, SigningKey, VerifyingKey,
    pkcs8::{DecodePrivateKey, DecodePublicKey},
};
use serde::{Deserialize, Serialize};

use crate::Topology;

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Publication {
    pub cluster: String,
    pub issued_at: u64,
    pub expires_at: u64,
    pub topology: Topology,
}

impl Publication {
    fn validate(&self) -> Result<()> {
        ensure!(!self.cluster.trim().is_empty(), "empty publication cluster");
        ensure!(
            self.issued_at < self.expires_at,
            "invalid publication window"
        );
        self.topology.validate()
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Bundle {
    payload: String,
    signature: String,
}

// Bind the publication schema and authenticate the exact JSON bytes, not a reserialization.
fn message(payload: &[u8]) -> Vec<u8> {
    [b"hybridscale/publication/v1\0".as_slice(), payload].concat()
}

/// Sign a validated publication with an Ed25519 PKCS#8 PEM key.
pub fn sign(publication: &Publication, private_pem: &str) -> Result<Vec<u8>> {
    publication.validate()?;
    let key = SigningKey::from_pkcs8_pem(private_pem)
        .map_err(|_| anyhow!("invalid Ed25519 private key"))?;
    let payload = serde_json::to_vec(publication)?;
    let signature = key.sign(&message(&payload));
    Ok(serde_json::to_vec(&Bundle {
        payload: STANDARD.encode(payload),
        signature: STANDARD.encode(signature.to_bytes()),
    })?)
}

/// Verify against a pinned public key and cluster at Unix second `now`.
pub fn verify(bundle: &[u8], public_pem: &str, cluster: &str, now: u64) -> Result<Publication> {
    let key = VerifyingKey::from_public_key_pem(public_pem)
        .map_err(|_| anyhow!("invalid Ed25519 public key"))?;
    let bundle: Bundle = serde_json::from_slice(bundle)?;
    let payload = STANDARD.decode(bundle.payload)?;
    let signature = Signature::from_slice(&STANDARD.decode(bundle.signature)?)?;
    key.verify_strict(&message(&payload), &signature)
        .map_err(|_| anyhow!("invalid publication signature"))?;

    let publication: Publication = serde_json::from_slice(&payload)?;
    publication.validate()?;
    ensure!(publication.cluster == cluster, "wrong publication cluster");
    ensure!(publication.issued_at <= now, "publication not yet valid");
    ensure!(now < publication.expires_at, "publication expired");
    Ok(publication)
}

#[cfg(test)]
mod tests;
