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

const T3_LABEL_PREFIX: &str = "T3 Code · ";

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
CREATE TABLE IF NOT EXISTS host_label (
    client TEXT PRIMARY KEY, requested TEXT NOT NULL, label TEXT NOT NULL, migrated_from TEXT);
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

pub(crate) fn pin_t3_label(db: &Connection, client: &str, label: &str) -> Result<String, String> {
    let recorded: Option<(String, String)> = db
        .query_row(
            "SELECT requested, label FROM host_label WHERE client = ?1",
            [client],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(failed)?;
    match recorded {
        None => {
            let unique = unique_label(label, &held_t3_labels(db, client)?);
            db.execute(
                "INSERT INTO host_label (client, requested, label) VALUES (?1, ?2, ?3)",
                [client, label, unique.as_str()],
            )
            .map_err(failed)?;
            Ok(unique)
        }
        Some((requested, unique))
            if link_session_label(&requested) == link_session_label(label) =>
        {
            Ok(unique)
        }
        Some((requested, _)) => Err(format!(
            "This host paired as \"{}\", so it cannot pair as \"{}\"; revoke it and link it again.",
            printable(&requested),
            printable(label)
        )),
    }
}

pub(crate) fn link_session_label(environment: &str) -> String {
    t3_client_name(&format!("{T3_LABEL_PREFIX}{environment}"))
}

pub(crate) fn held_t3_labels(db: &Connection, client: &str) -> Result<Vec<String>, String> {
    let mut statement = db
        .prepare("SELECT client, label, migrated_from FROM host_label")
        .map_err(failed)?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })
        .map_err(failed)?;
    let (mut held, mut own) = (Vec::new(), Vec::new());
    for row in rows {
        let (holder, label, migrated_from) = row.map_err(failed)?;
        let labels = std::iter::once(label)
            .chain(migrated_from)
            .map(|label| link_session_label(&label));
        if holder == client {
            own.extend(labels);
        } else {
            held.extend(labels);
        }
    }
    held.retain(|label| !own.contains(label));
    Ok(held)
}

fn unique_label(requested: &str, held: &[String]) -> String {
    let mut label = requested.to_owned();
    let mut number = 1;
    while held.contains(&link_session_label(&label)) {
        number += 1;
        let suffix = format!(" {number}");
        let room = T3_CLIENT_NAME_UNITS
            - T3_LABEL_PREFIX.encode_utf16().count()
            - suffix.encode_utf16().count();
        label = format!("{}{suffix}", fitted(requested, usize::MAX, room));
    }
    label
}

pub(crate) fn migrate(db: &Connection) -> Result<(), String> {
    let mut query = db
        .prepare("SELECT name FROM pragma_table_info('host_label')")
        .map_err(failed)?;
    let columns: Vec<String> = query
        .query_map([], |row| row.get(0))
        .map_err(failed)?
        .collect::<Result<_, _>>()
        .map_err(failed)?;
    if !columns.iter().any(|column| column == "requested") {
        db.execute_batch(
            "ALTER TABLE host_label ADD COLUMN requested TEXT NOT NULL DEFAULT '';
             UPDATE host_label SET requested = label;",
        )
        .map_err(failed)?;
    }
    if !columns.iter().any(|column| column == "migrated_from") {
        db.execute("ALTER TABLE host_label ADD COLUMN migrated_from TEXT", [])
            .map_err(failed)?;
    }
    let rows: Vec<(String, String)> = {
        let mut statement = db
            .prepare("SELECT client, label FROM host_label ORDER BY rowid")
            .map_err(failed)?;
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(failed)?
            .collect::<Result<_, _>>()
            .map_err(failed)?
    };
    let mut reserved: Vec<String> = rows
        .iter()
        .map(|(_, label)| link_session_label(label))
        .collect();
    let mut claimed = Vec::new();
    for (client, label) in rows {
        let session = link_session_label(&label);
        if claimed.contains(&session) {
            let unique = unique_label(&label, &reserved);
            db.execute(
                "UPDATE host_label SET label = ?1, migrated_from = ?2 WHERE client = ?3",
                [unique.as_str(), label.as_str(), client.as_str()],
            )
            .map_err(failed)?;
            reserved.push(link_session_label(&unique));
        } else {
            claimed.push(session);
        }
    }
    Ok(())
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

pub(crate) fn requested_t3_label(db: &Connection, client: &str) -> Result<Option<String>, String> {
    db.query_row(
        "SELECT requested FROM host_label WHERE client = ?1",
        [client],
        |row| row.get(0),
    )
    .optional()
    .map_err(failed)
}

pub(crate) fn own_session_labels(db: &Connection, client: &str) -> Result<Vec<String>, String> {
    let recorded: Option<(String, Option<String>)> = db
        .query_row(
            "SELECT label, migrated_from FROM host_label WHERE client = ?1",
            [client],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(failed)?;
    Ok(recorded
        .into_iter()
        .flat_map(|(label, migrated_from)| std::iter::once(label).chain(migrated_from))
        .map(|label| link_session_label(&label))
        .collect())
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
