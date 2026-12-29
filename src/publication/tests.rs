use super::*;
use crate::Peer;
use ed25519_dalek::pkcs8::{EncodePrivateKey, EncodePublicKey};

fn sample() -> Publication {
    Publication {
        cluster: "lab".into(),
        issued_at: 100,
        expires_at: 200,
        topology: Topology {
            schema: 1,
            nodes: vec![Peer {
                name: "east".into(),
                pod_cidr: "10.42.1.0/24".parse().unwrap(),
                tailnet_ip: [100, 64, 0, 1].into(),
            }],
        },
    }
}

fn public_key(key: &SigningKey) -> String {
    key.verifying_key()
        .to_public_key_pem(Default::default())
        .unwrap()
}

#[test]
fn round_trip_requires_pinned_key_cluster_and_half_open_window() {
    let key = SigningKey::from_bytes(&[1; 32]);
    let private = key.to_pkcs8_pem(Default::default()).unwrap();
    let public = public_key(&key);
    let bundle = sign(&sample(), &private).unwrap();
    for now in [100, 199] {
        assert_eq!(verify(&bundle, &public, "lab", now).unwrap(), sample());
    }
    for now in [99, 200] {
        assert!(verify(&bundle, &public, "lab", now).is_err());
    }
    assert!(verify(&bundle, &public, "other", 100).is_err());
    let other = public_key(&SigningKey::from_bytes(&[2; 32]));
    assert!(verify(&bundle, &other, "lab", 100).is_err());
}

#[test]
fn malformed_inputs_fail_without_echoing_key_text() {
    let error = sign(&sample(), "invalid-test-input").unwrap_err();
    assert_eq!(error.to_string(), "invalid Ed25519 private key");
    let public = public_key(&SigningKey::from_bytes(&[5; 32]));
    for raw in ["{", "{}", r#"{"payload":"e30=","signature":"AA=="}"#] {
        assert!(verify(raw.as_bytes(), &public, "lab", 100).is_err());
    }
}

#[test]
fn rejects_modified_payload_and_signatures_from_another_domain() {
    let key = SigningKey::from_bytes(&[3; 32]);
    let public = public_key(&key);
    let payload = serde_json::to_vec(&sample()).unwrap();
    let mut changed = sample();
    changed.expires_at += 1;
    for signature in [
        key.sign(&message(&serde_json::to_vec(&changed).unwrap())),
        key.sign(&payload),
    ] {
        let bundle = serde_json::to_vec(&Bundle {
            payload: STANDARD.encode(&payload),
            signature: STANDARD.encode(signature.to_bytes()),
        })
        .unwrap();
        assert!(verify(&bundle, &public, "lab", 100).is_err());
    }
}

#[test]
fn invalid_publications_are_rejected_even_with_a_valid_signature() {
    let key = SigningKey::from_bytes(&[4; 32]);
    let private = key.to_pkcs8_pem(Default::default()).unwrap();
    let public = public_key(&key);
    let mut invalid = sample();
    invalid.expires_at = invalid.issued_at;
    assert!(sign(&invalid, &private).is_err());

    let mut invalid = sample();
    invalid.topology.schema = 2;
    assert!(sign(&invalid, &private).is_err());
    let mut extra = serde_json::to_value(sample()).unwrap();
    extra["unknown"] = true.into();
    for payload in [
        serde_json::to_vec(&invalid).unwrap(),
        extra.to_string().into_bytes(),
    ] {
        let bundle = serde_json::to_vec(&Bundle {
            payload: STANDARD.encode(&payload),
            signature: STANDARD.encode(key.sign(&message(&payload)).to_bytes()),
        })
        .unwrap();
        assert!(verify(&bundle, &public, "lab", 100).is_err());
    }
}
