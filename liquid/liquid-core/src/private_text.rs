use std::io::{Error, ErrorKind, Write};
use std::path::{Path, PathBuf};

use aws_lc_rs::aead::{AES_256_GCM, Aad, NONCE_LEN, Nonce, RandomizedNonceKey};
use plain_files::Link;

pub const MAX_PRIVATE_TEXT: usize = 128 * 1024 * 1024;

const FORMAT: &[u8; 8] = b"LQPRIV01";
const TAG: usize = 16;
const SEALED: &str = "sealed";
const PENDING: &str = "pending";

pub enum PrivateText {
    Missing,
    Kept(Vec<u8>),
    SetAside(PathBuf),
}

pub struct PrivateTextStore {
    folder: PathBuf,
    key: RandomizedNonceKey,
}

impl PrivateTextStore {
    pub fn open(folder: &Path, key: &[u8; 32]) -> Result<Self, Error> {
        for entry in std::fs::read_dir(folder)? {
            let path = entry?.path();
            if name_of(&path, PENDING).is_some() {
                std::fs::remove_file(path)?;
            }
        }
        let key = RandomizedNonceKey::new(&AES_256_GCM, key)
            .map_err(|_| Error::other("the key does not fit"))?;
        Ok(Self {
            folder: folder.to_owned(),
            key,
        })
    }

    pub fn has_texts(folder: &Path) -> Result<bool, Error> {
        for entry in std::fs::read_dir(folder)? {
            let path = entry?.path();
            if name_of(&path, SEALED)
                .or_else(|| name_of(&path, PENDING))
                .is_some()
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn names(&self) -> Result<Vec<String>, Error> {
        let mut names = Vec::new();
        for entry in std::fs::read_dir(&self.folder)? {
            let path = entry?.path();
            names.extend(name_of(&path, SEALED).map(str::to_owned));
        }
        Ok(names)
    }

    pub fn read(&self, name: &str) -> Result<PrivateText, Error> {
        let path = self.path(name, SEALED)?;
        let file = match plain_files::read(&path, Link::Refuse) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(PrivateText::Missing),
            Err(_) if path.is_symlink() => return self.set_aside(name).map(PrivateText::SetAside),
            Err(error) => return Err(error),
        };
        let most = (FORMAT.len() + NONCE_LEN + MAX_PRIVATE_TEXT + TAG) as u64;
        let sealed = match file {
            Some(file) => plain_files::capped(file, most)?,
            None => None,
        };
        match sealed.and_then(|sealed| self.unseal(name, &sealed)) {
            Some(text) => Ok(PrivateText::Kept(text)),
            None => self.set_aside(name).map(PrivateText::SetAside),
        }
    }

    pub fn write(&self, name: &str, mut text: Vec<u8>) -> Result<(), Error> {
        let path = self.path(name, SEALED)?;
        if text.len() > MAX_PRIVATE_TEXT {
            return Err(Error::other("the text is too large to keep"));
        }
        let nonce = self
            .key
            .seal_in_place_append_tag(Aad::from(purpose(name)), &mut text)
            .map_err(|_| Error::other("the text could not be encrypted"))?;
        let pending = self.path(name, PENDING)?;
        plain_files::replace_through(&pending, &path, true, |_, file| {
            file.write_all(FORMAT)?;
            file.write_all(nonce.as_ref())?;
            file.write_all(&text)
        })
    }

    pub fn remove(&self, name: &str) -> Result<(), Error> {
        match std::fs::remove_file(self.path(name, SEALED)?) {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
            Ok(()) => plain_files::sync_folder(&self.folder),
        }
    }

    pub fn set_aside(&self, name: &str) -> Result<PathBuf, Error> {
        let path = self.path(name, SEALED)?;
        let mut count = 1;
        let aside = loop {
            let aside = path.with_extension(format!("unreadable-{count}"));
            match std::fs::symlink_metadata(&aside) {
                Err(error) if error.kind() == ErrorKind::NotFound => break aside,
                Err(error) => return Err(error),
                Ok(_) => count += 1,
            }
        };
        std::fs::rename(path, &aside)?;
        plain_files::sync_folder(&self.folder)?;
        Ok(aside)
    }

    fn unseal(&self, name: &str, sealed: &[u8]) -> Option<Vec<u8>> {
        let (nonce, text) = sealed
            .strip_prefix(FORMAT)?
            .split_first_chunk::<NONCE_LEN>()?;
        let mut text = text.to_vec();
        let nonce = Nonce::assume_unique_for_key(*nonce);
        let length = self
            .key
            .open_in_place(nonce, Aad::from(purpose(name)), &mut text)
            .ok()?
            .len();
        text.truncate(length);
        Some(text)
    }

    fn path(&self, name: &str, kind: &str) -> Result<PathBuf, Error> {
        if !is_name(name) {
            return Err(Error::other("this is no name for a private text"));
        }
        Ok(self.folder.join(format!("{name}.{kind}")))
    }
}

fn name_of<'a>(path: &'a Path, kind: &str) -> Option<&'a str> {
    let name = path.file_stem()?.to_str()?;
    (path.extension()? == kind && is_name(name)).then_some(name)
}

fn is_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-'))
}

fn purpose(name: &str) -> Vec<u8> {
    [FORMAT.as_slice(), name.as_bytes()].concat()
}
