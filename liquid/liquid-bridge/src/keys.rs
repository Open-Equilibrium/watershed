use std::io::{Read, Write};
use std::path::Path;

use crate::api::replica::{BridgeUnopened, BridgeUnopenedWhy};

pub(crate) trait Keys {
    fn read(&self, name: &str) -> Result<Option<[u8; 32]>, String>;
    fn write(&self, name: &str, key: &[u8; 32]) -> Result<(), String>;
    fn delete(&self, name: &str) -> Result<(), String>;
}

pub(crate) struct Keychain(pub(crate) &'static str);

pub(crate) const REPLICA_KEYS: Keychain = Keychain("Liquid replica key");

pub(crate) const PRIVATE_TEXT_KEYS: Keychain = Keychain("Liquid private text key");

const TOKEN_SERVICE: &str = "Liquid agent host token";

pub(crate) const KEY_NAME_FILE: &str = "replica.keyname";

const CREATING_FILE: &str = "replica.creating";

pub(crate) const DATABASE_FILE: &str = "replica.db";

pub(crate) fn path_name(folder: &Path) -> Result<String, String> {
    let folder = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    folder
        .to_str()
        .map(str::to_owned)
        .ok_or_else(|| "the replica's folder path is not UTF-8".into())
}

pub(crate) fn replica_key(
    dir: &Path,
    keys: &dyn Keys,
    has_database: bool,
) -> Result<[u8; 32], BridgeUnopened> {
    let path = path_name(dir)?;
    let name = read_key_name(dir)?;
    let stored = match &name {
        Some(name) => keys.read(name)?,
        None => None,
    };
    let filed = match stored {
        Some(_) => keys.read(&path).unwrap_or(None),
        None => keys.read(&path)?,
    };
    let created = !is_creating(dir)?;
    let key = match (stored, filed) {
        (Some(_), _) | (None, Some(_)) if !has_database && created => {
            return Err(BridgeUnopened {
                why: BridgeUnopenedWhy::Missing,
                text: dir.join(DATABASE_FILE).display().to_string(),
                untouched: true,
            });
        }
        (Some(key), _) | (None, Some(key)) => key,
        (None, None) if has_database => {
            return Err(BridgeUnopened {
                why: BridgeUnopenedWhy::NoKey,
                text: "the replica's key is missing from the keychain".into(),
                untouched: true,
            });
        }
        (None, None) => {
            write_whole(dir, CREATING_FILE, "")?;
            let mut key = [0u8; 32];
            getrandom::fill(&mut key).map_err(|error| error.to_string())?;
            key
        }
    };
    if stored.is_none() {
        let name = match name {
            Some(name) => name,
            None => {
                let name = random_hex()?;
                write_whole(dir, KEY_NAME_FILE, &name)?;
                name
            }
        };
        keys.write(&name, &key)?;
    }
    if filed == Some(key) {
        let _ = keys.delete(&path);
    }
    Ok(key)
}

pub(crate) fn private_text_key(keys: &dyn Keys) -> Result<[u8; 32], String> {
    const NAME: &str = "private-text";
    if let Some(key) = keys.read(NAME)? {
        return Ok(key);
    }
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(|error| error.to_string())?;
    keys.write(NAME, &key)?;
    keys.read(NAME)?
        .ok_or_else(|| "the keychain did not keep the key".into())
}

pub(crate) fn is_creating(dir: &Path) -> Result<bool, String> {
    let path = dir.join(CREATING_FILE);
    path.try_exists()
        .map_err(|error| format!("{}: {error}", path.display()))
}

pub(crate) fn end_creation(dir: &Path) -> Result<(), String> {
    let path = dir.join(CREATING_FILE);
    match std::fs::remove_file(&path) {
        Ok(()) => sync_folder(dir),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
    .map_err(|error| format!("{}: {error}", path.display()))
}

pub(crate) fn held_key(dir: &Path, keys: &dyn Keys) -> Result<Option<[u8; 32]>, String> {
    let path = path_name(dir)?;
    let stored = match read_key_name(dir)? {
        Some(name) => keys.read(&name)?,
        None => None,
    };
    match stored {
        Some(key) => Ok(Some(key)),
        None => keys.read(&path),
    }
}

fn read_key_name(dir: &Path) -> Result<Option<String>, String> {
    let path = dir.join(KEY_NAME_FILE);
    let failed =
        |error: std::io::Error| format!("the replica's key name {}: {error}", path.display());
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(
        &mut options,
        rustix::fs::OFlags::NONBLOCK.bits() as i32,
    );
    let file = match options.open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(failed(error)),
    };
    if !file.metadata().map_err(failed)?.is_file() {
        return Err(format!(
            "the replica's key name {} is no plain file",
            path.display()
        ));
    }
    let mut text = String::new();
    file.take(64).read_to_string(&mut text).map_err(failed)?;
    let name = text.trim();
    if name.len() != 32
        || !name
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(format!(
            "the replica's key name {} is malformed",
            path.display()
        ));
    }
    Ok(Some(name.to_owned()))
}

fn write_whole(dir: &Path, name: &str, text: &str) -> Result<(), String> {
    let path = dir.join(name);
    let temporary = dir.join(format!("{name}.tmp"));
    let _ = std::fs::remove_file(&temporary);
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .and_then(|mut file| {
            file.write_all(text.as_bytes())
                .and_then(|()| file.sync_all())
        });
    written
        .and_then(|()| std::fs::rename(&temporary, &path))
        .and_then(|()| sync_folder(dir))
        .map_err(|error| format!("{}: {error}", path.display()))
}

fn sync_folder(dir: &Path) -> std::io::Result<()> {
    if cfg!(unix) {
        std::fs::File::open(dir)?.sync_all()?;
    }
    Ok(())
}

pub(crate) fn random_hex() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| error.to_string())?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub(crate) trait Tokens {
    fn read(&self, address: &str) -> Result<Option<String>, String>;
    fn write(&self, address: &str, token: &str) -> Result<(), String>;
    fn delete(&self, address: &str) -> Result<(), String>;
}

impl Keychain {
    fn entry(service: &str, name: &str) -> Result<keyring::Entry, String> {
        keyring::Entry::new(service, name).map_err(|error| error.to_string())
    }
}

impl Keys for Keychain {
    fn read(&self, name: &str) -> Result<Option<[u8; 32]>, String> {
        match Self::entry(self.0, name)?.get_secret() {
            Ok(secret) => secret
                .try_into()
                .map(Some)
                .map_err(|_| "the keychain holds a key of the wrong length".into()),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    fn write(&self, name: &str, key: &[u8; 32]) -> Result<(), String> {
        Self::entry(self.0, name)?
            .set_secret(key)
            .map_err(|error| error.to_string())
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        match Self::entry(self.0, name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }
}

pub(crate) struct DeviceTokens {}

impl Tokens for DeviceTokens {
    fn read(&self, address: &str) -> Result<Option<String>, String> {
        match Keychain::entry(TOKEN_SERVICE, address)?.get_password() {
            Ok(token) => Ok(Some(token)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    fn write(&self, address: &str, token: &str) -> Result<(), String> {
        Keychain::entry(TOKEN_SERVICE, address)?
            .set_password(token)
            .map_err(|error| error.to_string())
    }

    fn delete(&self, address: &str) -> Result<(), String> {
        match Keychain::entry(TOKEN_SERVICE, address)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }
}
