use std::io::Write;
use std::path::Path;

use plain_files::Link;

use crate::api::replica::{BridgeUnopened, BridgeUnopenedWhy};

pub(crate) trait Keys {
    fn read(&self, name: &str) -> Result<Option<[u8; 32]>, String>;
    fn write(&self, name: &str, key: &[u8; 32]) -> Result<(), String>;
    fn delete(&self, name: &str) -> Result<(), String>;
}

pub(crate) struct Keychain(pub(crate) &'static str);

pub(crate) const REPLICA_KEYS: Keychain = Keychain("Liquid replica key");

pub(crate) const PRIVATE_TEXT_KEYS: Keychain = Keychain("Liquid private text key");

pub(crate) const KEY_STORE: &str = if cfg!(target_os = "macos") {
    "keychain"
} else {
    "system keyring"
};

const TOKEN_SERVICE: &str = "Liquid agent host token";

pub(crate) const KEY_NAME_FILE: &str = "replica.keyname";

const CREATING_FILE: &str = "replica.creating";

pub(crate) const DELETING_FILE: &str = "replica.deleting";

pub(crate) const DATABASE_FILE: &str = "replica.db";

pub(crate) fn replica_key(
    dir: &Path,
    keys: &dyn Keys,
    has_database: bool,
) -> Result<[u8; 32], BridgeUnopened> {
    let name = read_key_name(dir)?;
    let stored = match &name {
        Some(name) => keys.read(name)?,
        None => None,
    };
    let created = !is_creating(dir)?;
    match stored {
        Some(_) if !has_database && created => {
            return Err(BridgeUnopened {
                why: BridgeUnopenedWhy::Missing,
                text: dir.join(DATABASE_FILE).display().to_string(),
                untouched: true,
            });
        }
        Some(key) => return Ok(key),
        None if has_database => {
            return Err(BridgeUnopened {
                why: BridgeUnopenedWhy::NoKey,
                text: format!("the replica's key is missing from the {KEY_STORE}"),
                untouched: true,
            });
        }
        None => write_whole(dir, CREATING_FILE, "")?,
    }
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(|error| error.to_string())?;
    let name = match name {
        Some(name) => name,
        None => {
            let name = random_hex()?;
            write_whole(dir, KEY_NAME_FILE, &name)?;
            name
        }
    };
    keys.write(&name, &key)?;
    Ok(key)
}

pub(crate) fn private_text_store(
    dir: &Path,
    keys: &dyn Keys,
    start_empty: bool,
) -> Result<Option<liquid_core::PrivateTextStore>, String> {
    use liquid_core::PrivateTextStore;
    const ACTIVE: &str = "private-text.active";
    let failed = |error: std::io::Error| error.to_string();
    let active = read_name_with(&dir.join(ACTIVE), Link::Refuse)?;
    let name = active.as_deref().unwrap_or("private-text");
    let folder = active
        .as_ref()
        .map_or_else(|| dir.to_owned(), |id| dir.join(id));
    let open = |folder: &Path, key: &[u8; 32]| PrivateTextStore::open(folder, key).map_err(failed);
    if let Some(key) = keys.read(name)? {
        return open(&folder, &key).map(Some);
    }
    if !start_empty && (active.is_some() || PrivateTextStore::has_texts(dir).map_err(failed)?) {
        return Ok(None);
    }
    let fresh = random_hex()?;
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(|error| error.to_string())?;
    if start_empty && let Some(back) = keys.read(name)? {
        return open(&folder, &back).map(Some);
    }
    keys.write(&fresh, &key)?;
    if keys.read(&fresh)? != Some(key) {
        return Err(format!("the {KEY_STORE} did not keep the key"));
    }
    let folder = dir.join(&fresh);
    std::fs::create_dir(&folder).map_err(failed)?;
    let store = open(&folder, &key)?;
    plain_files::sync_folder(dir).map_err(failed)?;
    if let Err(error) = write_whole(dir, ACTIVE, &fresh) {
        return Err(match read_name_with(&dir.join(ACTIVE), Link::Refuse) {
            Ok(Some(now)) if now == fresh => format!(
                "The new private text folder is active, but the switch could not be synced. {error}"
            ),
            Ok(_) => error,
            Err(_) => format!("Could not verify which private text folder is active. {error}"),
        });
    }
    Ok(Some(store))
}

pub(crate) fn is_creating(dir: &Path) -> Result<bool, String> {
    let path = dir.join(CREATING_FILE);
    path.try_exists()
        .map_err(|error| format!("{}: {error}", path.display()))
}

pub(crate) fn end_creation(dir: &Path) -> Result<(), String> {
    let path = dir.join(CREATING_FILE);
    match std::fs::remove_file(&path) {
        Ok(()) => plain_files::sync_folder(dir),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
    .map_err(|error| format!("{}: {error}", path.display()))
}

pub(crate) fn held_key(dir: &Path, keys: &dyn Keys) -> Result<Option<[u8; 32]>, String> {
    match read_key_name(dir)? {
        Some(name) => keys.read(&name),
        None => Ok(None),
    }
}

pub(crate) fn forget_key(dir: &Path, name: &str, keys: &dyn Keys) -> Result<(), String> {
    if sibling(dir, |other| match read_key_name(other) {
        Ok(Some(held)) => held == name,
        Ok(None) => other.join(DATABASE_FILE).try_exists().unwrap_or(true),
        Err(_) => true,
    })? {
        return Ok(());
    }
    keys.delete(name)
}

pub(crate) fn sibling(dir: &Path, holds: impl Fn(&Path) -> bool) -> Result<bool, String> {
    let root = dir.parent().ok_or("a Workspace folder has a parent")?;
    for entry in std::fs::read_dir(root).map_err(|error| error.to_string())? {
        let other = entry.map_err(|error| error.to_string())?.path();
        if other != dir
            && std::fs::metadata(&other).map_or(true, |found| found.is_dir() && holds(&other))
        {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) fn read_key_name(dir: &Path) -> Result<Option<String>, String> {
    read_name(&dir.join(KEY_NAME_FILE))
}

pub(crate) fn read_name(path: &Path) -> Result<Option<String>, String> {
    read_name_with(path, Link::Follow)
}

pub(crate) fn read_name_with(path: &Path, link: Link) -> Result<Option<String>, String> {
    let failed =
        |error: std::io::Error| format!("the replica's key name {}: {error}", path.display());
    let file = match plain_files::read(path, link) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(failed(error)),
    };
    let Some(file) = file else {
        return Err(format!(
            "the replica's key name {} is no plain file",
            path.display()
        ));
    };
    let bytes = plain_files::capped(file, 64).map_err(failed)?;
    let text = String::from_utf8(bytes.unwrap_or_default()).unwrap_or_default();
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

pub(crate) fn write_whole(dir: &Path, name: &str, text: &str) -> Result<(), String> {
    let path = dir.join(name);
    let unfinished = dir.join(format!("{name}.tmp"));
    let _ = std::fs::remove_file(&unfinished);
    let fill = |_: &Path, file: &mut std::fs::File| file.write_all(text.as_bytes());
    plain_files::replace_through(&unfinished, &path, false, fill)
        .map_err(|error| format!("{}: {error}", path.display()))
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

pub(crate) fn refused(error: keyring::Error) -> String {
    match error {
        keyring::Error::NoDefaultStore => "Liquid keeps its keys in the system keyring, and none \
            answered. Set up GNOME Keyring or KWallet, then start Liquid again."
            .into(),
        keyring::Error::NoStorageAccess(why) if format!("{why:?}") == "NoResult" => {
            "The system keyring is not set up yet. Sign in to this computer with your password, or \
            create a default keyring in Passwords and Keys, then try again."
                .into()
        }
        keyring::Error::NoStorageAccess(_) if cfg!(target_os = "linux") => {
            "The system keyring is locked. Unlock it, then try again.".into()
        }
        error => error.to_string(),
    }
}

#[cfg(target_os = "linux")]
fn connected_again() -> bool {
    zbus_secret_service_keyring_store::Store::new()
        .map(|store| keyring_core::set_default_store(store))
        .is_ok()
}

fn kept(written: Option<()>) -> Result<(), String> {
    written.ok_or_else(|| format!("the {KEY_STORE} did not keep it"))
}

impl Keychain {
    fn entry<T>(
        service: &str,
        name: &str,
        act: impl Fn(&keyring::Entry) -> keyring::Result<T>,
    ) -> Result<Option<T>, String> {
        let once = || keyring::Entry::new(service, name).and_then(|entry| act(&entry));
        let outcome = match once() {
            #[cfg(target_os = "linux")]
            Err(keyring::Error::PlatformFailure(_)) if connected_again() => once(),
            outcome => outcome,
        };
        match outcome {
            Ok(done) => Ok(Some(done)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(refused(error)),
        }
    }
}

impl Keys for Keychain {
    fn read(&self, name: &str) -> Result<Option<[u8; 32]>, String> {
        Self::entry(self.0, name, keyring::Entry::get_secret)?
            .map(|secret| secret.try_into())
            .transpose()
            .map_err(|_| format!("the {KEY_STORE} holds a key of the wrong length"))
    }

    fn write(&self, name: &str, key: &[u8; 32]) -> Result<(), String> {
        Self::entry(self.0, name, |entry| entry.set_secret(key)).and_then(kept)
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        Self::entry(self.0, name, keyring::Entry::delete_credential).map(drop)
    }
}

pub(crate) struct DeviceTokens {}

impl Tokens for DeviceTokens {
    fn read(&self, address: &str) -> Result<Option<String>, String> {
        Keychain::entry(TOKEN_SERVICE, address, keyring::Entry::get_password)
    }

    fn write(&self, address: &str, token: &str) -> Result<(), String> {
        Keychain::entry(TOKEN_SERVICE, address, |entry| entry.set_password(token)).and_then(kept)
    }

    fn delete(&self, address: &str) -> Result<(), String> {
        Keychain::entry(TOKEN_SERVICE, address, keyring::Entry::delete_credential).map(drop)
    }
}
