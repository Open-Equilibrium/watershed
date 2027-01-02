use std::io::ErrorKind;
use std::path::Path;

use plain_files::Link;

use super::{SessionLock, check_same, local_id};
use crate::api::replica::BridgeCleanup;
use crate::keys::{random_hex, sibling, write_whole};

pub(super) const FILE: &str = "replica.web";
const PREFIX: &str = "6C697175-6964-7765-";

fn valid(name: &str) -> bool {
    name.strip_prefix(PREFIX).is_some_and(|suffix| {
        suffix.len() == 17
            && suffix.bytes().enumerate().all(|(index, byte)| {
                if index == 4 {
                    byte == b'-'
                } else {
                    byte.is_ascii_hexdigit()
                }
            })
    })
}

fn read(dir: &Path) -> Result<Option<(String, String)>, String> {
    let file = match plain_files::read(&dir.join(FILE), Link::Refuse) {
        Ok(Some(file)) => file,
        Ok(None) => return Ok(None),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    Ok(plain_files::capped(file, 128)
        .map_err(|error| error.to_string())?
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .and_then(|text| {
            let (owner, store) = text.split_once(' ')?;
            let (key, folder) = owner.split_once('-')?;
            (key.len() == 32
                && key.bytes().all(|b| b.is_ascii_hexdigit())
                && folder.parse::<u128>().is_ok()
                && valid(store))
            .then(|| (owner.to_owned(), store.to_owned()))
        }))
}

fn owned(dir: &Path, id: &str) -> Result<Option<String>, String> {
    Ok(read(dir)?.and_then(|(owner, store)| (owner == id).then_some(store)))
}

pub(super) fn cleanup(
    dir: &Path,
    removed: Option<&BridgeCleanup>,
) -> Result<Option<BridgeCleanup>, String> {
    let workspace = local_id(dir)?;
    let mut store = owned(dir, &workspace)?;
    if let Some(name) = &store
        && sibling(dir, |other| match read(other) {
            Ok(record) => record.is_some_and(|(_, id)| &id == name),
            Err(_) => true,
        })?
    {
        store = None;
    }
    let pending = BridgeCleanup { workspace, store };
    match removed {
        Some(done) if done == &pending => Ok(None),
        Some(_) => Err("The Workspace changed".into()),
        None => Ok(Some(pending)),
    }
}

impl SessionLock {
    pub(crate) fn web_store(&self, owner: &str) -> Result<String, String> {
        check_same(&self.0, &self.1)?;
        let dir = self.1.parent().ok_or("Missing Workspace folder")?;
        if let Some(name) = owned(dir, owner)? {
            return Ok(name);
        }
        let hex = random_hex()?;
        let name = format!("{PREFIX}{}-{}", &hex[..4], &hex[4..16]);
        write_whole(dir, FILE, &format!("{owner} {name}"))?;
        Ok(name)
    }
}
