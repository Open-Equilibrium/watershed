use std::fs::{File, OpenOptions};
use std::io::{Error, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

use aws_lc_rs::aead::{AES_256_GCM, Aad, NONCE_LEN, Nonce, RandomizedNonceKey};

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
        owned_folder(folder)?;
        for entry in std::fs::read_dir(folder)? {
            let path = entry?.path();
            if path.extension().is_some_and(|kind| kind == PENDING) {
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

    pub fn names(&self) -> Result<Vec<String>, Error> {
        let mut names = Vec::new();
        for entry in std::fs::read_dir(&self.folder)? {
            let path = entry?.path();
            let name = path.file_stem().and_then(|name| name.to_str());
            if let Some(name) = name
                && path.extension().is_some_and(|kind| kind == SEALED)
                && is_name(name)
            {
                names.push(name.to_owned());
            }
        }
        Ok(names)
    }

    pub fn read(&self, name: &str) -> Result<PrivateText, Error> {
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::custom_flags(
            &mut options,
            (rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32,
        );
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::custom_flags(&mut options, 0x0020_0000);
        let path = self.path(name, SEALED)?;
        let file = match options.open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(PrivateText::Missing),
            Err(_) if path.is_symlink() => return self.set_aside(name).map(PrivateText::SetAside),
            Err(error) => return Err(error),
        };
        let most = (FORMAT.len() + NONCE_LEN + MAX_PRIVATE_TEXT + TAG) as u64;
        let metadata = file.metadata()?;
        let mut sealed = Vec::new();
        if metadata.is_file() && metadata.len() <= most {
            file.take(most).read_to_end(&mut sealed)?;
        }
        match self.unseal(name, &sealed) {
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
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&pending)?;
        let written = file
            .write_all(FORMAT)
            .and_then(|()| file.write_all(nonce.as_ref()))
            .and_then(|()| file.write_all(&text))
            .and_then(|()| file.sync_all());
        drop(file);
        let written = written.and_then(|()| std::fs::rename(&pending, path));
        if written.is_err() {
            let _ = std::fs::remove_file(&pending);
        }
        written.and_then(|()| self.sync())
    }

    pub fn remove(&self, name: &str) -> Result<(), Error> {
        match std::fs::remove_file(self.path(name, SEALED)?) {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
            Ok(()) => self.sync(),
        }
    }

    pub fn set_aside(&self, name: &str) -> Result<PathBuf, Error> {
        let path = self.path(name, SEALED)?;
        let mut count = 1;
        let aside = loop {
            let aside = self.path(name, &format!("unreadable-{count}"))?;
            match std::fs::symlink_metadata(&aside) {
                Err(error) if error.kind() == ErrorKind::NotFound => break aside,
                Err(error) => return Err(error),
                Ok(_) => count += 1,
            }
        };
        std::fs::rename(path, &aside)?;
        self.sync()?;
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

    fn sync(&self) -> Result<(), Error> {
        if cfg!(unix) {
            File::open(&self.folder)?.sync_all()?;
        }
        Ok(())
    }
}

fn owned_folder(folder: &Path) -> Result<(), Error> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)?;
    #[cfg(unix)]
    std::fs::set_permissions(folder, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    Ok(())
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
