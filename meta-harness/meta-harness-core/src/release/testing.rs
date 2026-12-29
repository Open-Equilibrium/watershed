use std::path::Path;

use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use reqwest::Certificate;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{PublicKey, RecoveryNotice, ReleaseKeys, ReleaseSource, ReleaseStatement};

pub const RELEASES: &str = "META_HARNESS_TEST_RELEASES";

pub struct Keys {
    pub release: Ed25519KeyPair,
    pub recovery: Ed25519KeyPair,
}

#[derive(Deserialize)]
struct Releases {
    address: String,
    certificate: String,
    release: PublicKey,
    recovery: PublicKey,
}

impl Keys {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self {
            release: key(),
            recovery: key(),
        }
    }

    pub fn built_in(&self) -> ReleaseKeys {
        ReleaseKeys {
            release: public(&self.release),
            recovery: public(&self.recovery),
        }
    }

    pub fn release(&self, statement: &Value) -> Result<ReleaseStatement, String> {
        let sent = signed(statement, &self.release);
        self.built_in().release_statement(&sent, None)
    }

    pub fn notice(&self, statement: &Value) -> RecoveryNotice {
        let sent = signed(statement, &self.recovery);
        self.built_in().recovery_notice(&sent).unwrap()
    }

    pub fn releases(&self, server: &str) -> String {
        let mut releases: Value = serde_json::from_str(server).unwrap();
        releases["release"] = json!(public(&self.release));
        releases["recovery"] = json!(public(&self.recovery));
        releases.to_string()
    }
}

pub(crate) fn key() -> Ed25519KeyPair {
    Ed25519KeyPair::generate().unwrap()
}

pub(crate) fn public(key: &Ed25519KeyPair) -> PublicKey {
    key.public_key().as_ref().try_into().unwrap()
}

pub fn signed(statement: &Value, key: &Ed25519KeyPair) -> Vec<u8> {
    let statement = statement.to_string();
    let signature = STANDARD.encode(key.sign(statement.as_bytes()));
    json!({"statement": statement, "signature": signature})
        .to_string()
        .into_bytes()
}

pub fn recovery(number: u64, release: &Ed25519KeyPair) -> Value {
    json!({
        "format": "watershed-recovery-1",
        "number": number,
        "release_key": STANDARD.encode(public(release)),
        "withdrawn": [],
    })
}

pub(crate) fn source(releases: &str) -> Result<ReleaseSource, String> {
    let releases: Releases = serde_json::from_str(releases).map_err(|e| e.to_string())?;
    let keys = ReleaseKeys {
        release: releases.release,
        recovery: releases.recovery,
    };
    let only = Certificate::from_pem(releases.certificate.as_bytes());
    ReleaseSource::new(
        &releases.address,
        keys,
        Some(only.map_err(|e| e.to_string())?),
    )
}

pub(super) fn named() -> Option<Result<ReleaseSource, String>> {
    let file = std::env::var_os(RELEASES)?;
    let releases = std::fs::read_to_string(Path::new(&file)).map_err(|e| e.to_string());
    Some(releases.and_then(|releases| source(&releases)))
}
