mod links;
mod pairing;

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::store::failed;
use crate::util::hex;

pub use links::{HostList, LinkedHostInfo};
pub(crate) use links::{Links, linked_environment};
pub use pairing::ClientInfo;
pub(crate) use pairing::{client, fitted, invite, pair, paired, printable, revoke};

pub const DEFAULT_REMOTE_PORT: u16 = 3774;

const T3_CLIENT_NAME_UNITS: usize = 100;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS pairing (
    code_hash TEXT PRIMARY KEY, kind TEXT NOT NULL, access TEXT NOT NULL,
    expires_ms INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS client (
    token_hash TEXT PRIMARY KEY, kind TEXT NOT NULL, access TEXT NOT NULL, name TEXT NOT NULL,
    created_ms INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS host_link (
    name TEXT PRIMARY KEY, address TEXT NOT NULL UNIQUE, token TEXT NOT NULL, access TEXT NOT NULL,
    environment TEXT NOT NULL, client TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS host_label (client TEXT PRIMARY KEY, label TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS setting (key TEXT PRIMARY KEY, value TEXT NOT NULL);
";

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ClientKind {
    Device,
    Host,
}

impl ClientKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Device => "device",
            Self::Host => "host",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "device" => Some(Self::Device),
            "host" => Some(Self::Host),
            _ => None,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Access {
    ReadOnly,
    ApprovalRequired,
    AutoAcceptEdits,
    #[default]
    Auto,
    FullAccess,
}

impl Access {
    pub const ALL: [Self; 5] = [
        Self::ReadOnly,
        Self::ApprovalRequired,
        Self::AutoAcceptEdits,
        Self::Auto,
        Self::FullAccess,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadOnly => "read-only",
            Self::ApprovalRequired => "approval-required",
            Self::AutoAcceptEdits => "auto-accept-edits",
            Self::Auto => "auto",
            Self::FullAccess => "full-access",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|level| level.as_str() == text)
    }

    pub(crate) fn permissions(self) -> crate::Permissions {
        match self {
            Self::ReadOnly | Self::ApprovalRequired => crate::Permissions::Supervised,
            Self::AutoAcceptEdits => crate::Permissions::AutoAcceptEdits,
            Self::Auto => crate::Permissions::Auto,
            Self::FullAccess => crate::Permissions::FullAccess,
        }
    }
}

pub(crate) fn pin_t3_label(db: &Connection, client: &str, label: &str) -> Result<(), String> {
    match t3_label(db, client)? {
        None => db
            .execute(
                "INSERT INTO host_label (client, label) VALUES (?1, ?2)",
                [client, label],
            )
            .map(|_| ())
            .map_err(failed),
        Some(recorded) if link_session_label(&recorded) == link_session_label(label) => Ok(()),
        Some(recorded) => Err(format!(
            "This host paired as \"{}\", so it cannot pair as \"{}\"; revoke it and link it again.",
            printable(&recorded),
            printable(label)
        )),
    }
}

pub(crate) fn link_session_label(environment: &str) -> String {
    t3_client_name(&format!("T3 Code · {environment}"))
}

pub(crate) fn kept_t3_labels(db: &Connection, revoked: &str) -> Result<Vec<String>, String> {
    let own = t3_label(db, revoked)?.map(|label| link_session_label(&label));
    let mut statement = db
        .prepare("SELECT label FROM host_label WHERE client != ?1")
        .map_err(failed)?;
    let rows = statement
        .query_map([revoked], |row| row.get::<_, String>(0))
        .map_err(failed)?;
    let mut kept = Vec::new();
    for row in rows {
        let label = link_session_label(&row.map_err(failed)?);
        if own.as_ref() != Some(&label) {
            kept.push(label);
        }
    }
    Ok(kept)
}

fn t3_client_name(name: &str) -> String {
    let units: Vec<u16> = name
        .trim_matches(is_js_space)
        .encode_utf16()
        .take(T3_CLIENT_NAME_UNITS)
        .collect();
    String::from_utf16_lossy(&units)
}

fn is_js_space(c: char) -> bool {
    const SPACES: [char; 14] = [
        '\t', '\n', '\u{b}', '\u{c}', '\r', ' ', '\u{a0}', '\u{1680}', '\u{2028}', '\u{2029}',
        '\u{202f}', '\u{205f}', '\u{3000}', '\u{feff}',
    ];
    SPACES.contains(&c) || ('\u{2000}'..='\u{200a}').contains(&c)
}

pub(crate) fn t3_label(db: &Connection, client: &str) -> Result<Option<String>, String> {
    db.query_row(
        "SELECT label FROM host_label WHERE client = ?1",
        [client],
        |row| row.get(0),
    )
    .optional()
    .map_err(failed)
}

pub(crate) fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).expect("the operating system provides random bytes");
    bytes
}

pub(crate) fn new_token() -> String {
    hex(&random::<32>())
}

fn digest(text: &str) -> String {
    hex(&Sha256::digest(text.as_bytes()))
}

pub(crate) fn same(given: &[u8], expected: &[u8]) -> bool {
    given.len() == expected.len()
        && given
            .iter()
            .zip(expected)
            .fold(0u8, |diff, (a, b)| diff | (a ^ b))
            == 0
}

pub(crate) fn remote_port(db: &Connection) -> Result<Option<u16>, String> {
    let value: Option<String> = db
        .query_row(
            "SELECT value FROM setting WHERE key = 'remote_port'",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(failed)?;
    Ok(value.and_then(|value| value.parse().ok()))
}

pub(crate) fn set_remote_port(db: &Connection, port: Option<u16>) -> Result<(), String> {
    match port {
        Some(port) => db.execute(
            "INSERT INTO setting (key, value) VALUES ('remote_port', ?1) \
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [port.to_string()],
        ),
        None => db.execute("DELETE FROM setting WHERE key = 'remote_port'", []),
    }
    .map(|_| ())
    .map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_levels_order_from_read_only_to_full_access() {
        let mut levels = Access::ALL;
        levels.reverse();
        levels.sort();
        assert_eq!(levels, Access::ALL);
        assert!(Access::ApprovalRequired < Access::Auto);
    }
}
