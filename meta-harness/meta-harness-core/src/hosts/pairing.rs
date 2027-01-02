use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use super::{Access, ClientKind, digest, new_token, random, same};
use crate::database::{Database, failed};
use crate::device_threads::Pairing;
use crate::store::{count, sql};

const CODE_TTL_MS: u64 = 5 * 60_000;

const MAX_CODES: usize = 5;

const CODE_LETTERS: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";

const REFUSED_CODE: &str = "That pairing code is wrong, already used or expired.";

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ClientInfo {
    pub name: String,
    pub kind: ClientKind,
    pub access: Access,
    pub since_ms: u64,
}

fn new_code() -> String {
    let letters: String = random::<8>()
        .iter()
        .map(|b| char::from(CODE_LETTERS[usize::from(*b) % CODE_LETTERS.len()]))
        .collect();
    format!("{}-{}", &letters[..4], &letters[4..])
}

pub(crate) fn printable(name: &str) -> String {
    let cleaned: String = name.chars().filter(|c| !c.is_control()).collect();
    match fitted(&cleaned, 64, 100) {
        text if text.is_empty() => "unnamed".to_owned(),
        text => text,
    }
}

pub(crate) fn fitted(text: &str, chars: usize, units: usize) -> String {
    let mut used = 0;
    let fitting: String = text
        .trim_matches(is_space)
        .chars()
        .take(chars)
        .take_while(|c| {
            used += c.len_utf16();
            used <= units
        })
        .collect();
    fitting.trim_matches(is_space).to_owned()
}

fn is_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

fn normal(code: &str) -> String {
    code.chars()
        .filter(|c| *c != '-' && !c.is_whitespace())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

pub(crate) fn invite(
    db: &Connection,
    kind: ClientKind,
    access: Access,
    now: u64,
) -> Result<String, String> {
    db.run("DELETE FROM pairing WHERE expires_ms <= ?1", [sql(now)])?;
    let live: i64 = db.one("SELECT COUNT(*) FROM pairing", [], |row| row.get(0))?;
    if live >= i64::try_from(MAX_CODES).unwrap_or(i64::MAX) {
        return Err(format!(
            "At most {MAX_CODES} pairing codes are live; pair with one of them or wait 5 minutes."
        ));
    }
    let code = new_code();
    db.run(
        "INSERT INTO pairing (code_hash, kind, access, expires_ms) VALUES (?1, ?2, ?3, ?4)",
        params![
            digest(&normal(&code)),
            kind.word(),
            access.word(),
            sql(now + CODE_TTL_MS)
        ],
    )?;
    Ok(code)
}

pub(crate) fn pair(
    db: &Connection,
    code: &str,
    name: &str,
    now: u64,
) -> Result<(String, Access), String> {
    let tx = db.unchecked_transaction().map_err(failed)?;
    let wanted = digest(&normal(code));
    let codes: Vec<(String, String, String)> = tx.all(
        "SELECT code_hash, kind, access FROM pairing WHERE expires_ms > ?1",
        [sql(now)],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let mut found = None;
    for (hash, kind, access) in codes {
        if same(hash.as_bytes(), wanted.as_bytes()) {
            found = ClientKind::of(&kind).zip(Access::of(&access));
        }
    }
    let (kind, access) = found.ok_or(REFUSED_CODE)?;
    let name = printable(name);
    let taken: i64 = tx.one(
        "SELECT COUNT(*) FROM client WHERE name = ?1",
        [&name],
        |row| row.get(0),
    )?;
    if taken > 0 {
        return Err(format!(
            "A client named {name} is paired already; pair under another name."
        ));
    }
    tx.run("DELETE FROM pairing WHERE code_hash = ?1", [&wanted])?;
    let token = new_token();
    tx.run(
        "INSERT INTO client (token_hash, kind, access, name, created_ms) \
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![digest(&token), kind.word(), access.word(), name, sql(now)],
    )?;
    tx.commit().map_err(failed)?;
    Ok((token, access))
}

pub(crate) fn client(
    db: &Connection,
    token: &str,
) -> Result<Option<(ClientKind, Access, Pairing)>, String> {
    let wanted = digest(token);
    let clients: Vec<(String, String, String, Pairing)> = db.all(
        "SELECT token_hash, kind, access, name, created_ms FROM client",
        [],
        |row| {
            let pairing = Pairing {
                client: row.get(3)?,
                since_ms: row.get(4)?,
            };
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, pairing))
        },
    )?;
    let mut found = None;
    for (hash, kind, access, pairing) in clients {
        if same(hash.as_bytes(), wanted.as_bytes()) {
            found = ClientKind::of(&kind)
                .zip(Access::of(&access))
                .map(|(kind, access)| (kind, access, pairing));
        }
    }
    Ok(found)
}

pub(crate) fn paired(db: &Connection, name: &str, since: i64) -> Result<Access, String> {
    let access: Option<String> = db.found(
        "SELECT access FROM client WHERE name = ?1 AND created_ms = ?2 AND kind = 'host'",
        params![name, since],
        |row| row.get(0),
    )?;
    access
        .as_deref()
        .and_then(Access::of)
        .ok_or_else(|| "This host is no longer paired here.".to_owned())
}

pub(crate) fn revoke(db: &Connection, name: &str) -> Result<bool, String> {
    let tx = db.unchecked_transaction().map_err(failed)?;
    tx.run("DELETE FROM host_label WHERE client = ?1", [name])?;
    let removed = tx.changed("DELETE FROM client WHERE name = ?1", [name])?;
    tx.commit().map_err(failed)?;
    Ok(removed > 0)
}

pub(crate) fn pairing(db: &Connection, name: &str) -> Result<Option<Pairing>, String> {
    let sql = "SELECT created_ms FROM client WHERE name = ?1";
    let since_ms = db.found(sql, [name], |row| row.get(0))?;
    Ok(since_ms.map(|since_ms| Pairing {
        client: name.to_owned(),
        since_ms,
    }))
}

pub(crate) fn clients(db: &Connection) -> Result<Vec<ClientInfo>, String> {
    let sql = "SELECT name, kind, access, created_ms FROM client ORDER BY name";
    let rows: Vec<(String, String, String, i64)> = db.all(sql, [], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
    })?;
    rows.into_iter()
        .map(|(name, kind, access, since)| {
            Ok(ClientInfo {
                name,
                kind: ClientKind::of(&kind)
                    .ok_or("The Meta-Harness store holds an unknown client kind.")?,
                access: Access::of(&access)
                    .ok_or("The Meta-Harness store holds an unknown access level.")?,
                since_ms: count(since),
            })
        })
        .collect()
}
