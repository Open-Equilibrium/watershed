use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

use rustix::fs::OFlags;
use sha2::{Digest, Sha256};

const BLOCK: usize = 1024 * 1024;
const PRIVATE_FOLDER: u32 = 0o700;
const READ_ONLY: u32 = 0o400;
const SPARE: u64 = 1_000_000_000;

#[derive(Clone, Debug)]
pub struct Source {
    pub url: String,
    pub name: String,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Checked<T> {
    Good(T),
    Missing,
    Wrong,
    Ended,
}

#[derive(Clone)]
pub(crate) struct Store {
    folder: PathBuf,
    source: Source,
}

impl Store {
    pub(crate) fn new(folder: PathBuf, source: Source) -> Self {
        Self { folder, source }
    }

    pub(crate) fn source(&self) -> &Source {
        &self.source
    }

    fn path(&self) -> PathBuf {
        self.folder.join(&self.source.name)
    }

    fn part(&self) -> PathBuf {
        self.folder.join(format!("{}.part", self.source.name))
    }

    pub(crate) fn lock(&self) -> io::Result<Option<File>> {
        self.prepare()?;
        let lock = plain(
            OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false),
            &self.folder.join("lock"),
        )?;
        match lock.try_lock() {
            Ok(()) => Ok(Some(lock)),
            Err(fs::TryLockError::WouldBlock) => Ok(None),
            Err(fs::TryLockError::Error(error)) => Err(error),
        }
    }

    fn prepare(&self) -> io::Result<()> {
        fs::create_dir_all(&self.folder)?;
        fs::set_permissions(&self.folder, fs::Permissions::from_mode(PRIVATE_FOLDER))
    }

    pub(crate) fn loaded(&self) -> u64 {
        fs::symlink_metadata(self.part()).map_or(0, |part| part.len())
    }

    pub(crate) fn held(&self) -> Checked<()> {
        match fs::symlink_metadata(self.path()) {
            Ok(found) if found.is_file() && found.len() == self.source.bytes => Checked::Good(()),
            Ok(_) => Checked::Wrong,
            Err(_) => Checked::Missing,
        }
    }

    pub(crate) fn lacks_space(&self) -> io::Result<Option<(u64, u64)>> {
        self.prepare()?;
        let needs = self.source.bytes.saturating_sub(self.loaded()) + SPARE;
        let disk = rustix::fs::statvfs(self.folder.as_path())?;
        let free = disk.f_bavail.saturating_mul(disk.f_frsize);
        Ok((free < needs).then_some((needs, free)))
    }

    pub(crate) fn append(&self) -> io::Result<(File, u64)> {
        self.prepare()?;
        let part = plain(
            OpenOptions::new().append(true).create(true).mode(0o600),
            &self.part(),
        )?;
        let loaded = part.metadata()?.len();
        Ok((part, loaded))
    }

    pub(crate) fn drop_whole(&self) {
        let _ = fs::remove_file(self.path());
    }

    pub(crate) fn drop_part(&self) {
        let _ = fs::remove_file(self.part());
    }

    pub(crate) fn open(&self, ended: &dyn Fn() -> bool) -> io::Result<Checked<File>> {
        self.verified(&self.path(), ended)
    }

    pub(crate) fn finish(&self, ended: &dyn Fn() -> bool) -> io::Result<Checked<()>> {
        let part = self.part();
        Ok(match self.verified(&part, ended)? {
            Checked::Good(file) => {
                file.set_permissions(fs::Permissions::from_mode(READ_ONLY))?;
                file.sync_all()?;
                fs::rename(part, self.path())?;
                Checked::Good(())
            }
            Checked::Wrong => {
                self.drop_part();
                Checked::Wrong
            }
            Checked::Missing => Checked::Missing,
            Checked::Ended => Checked::Ended,
        })
    }

    pub(crate) fn remove(&self) -> io::Result<()> {
        for path in [self.path(), self.part()] {
            match fs::remove_file(path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        Ok(())
    }

    fn verified(&self, path: &Path, ended: &dyn Fn() -> bool) -> io::Result<Checked<File>> {
        let mut file = match plain(OpenOptions::new().read(true), path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Checked::Missing),
            Err(error) => return Err(error),
        };
        if file.metadata()?.len() != self.source.bytes {
            return Ok(Checked::Wrong);
        }
        let mut hash = Sha256::new();
        let mut block = vec![0; BLOCK];
        loop {
            if ended() {
                return Ok(Checked::Ended);
            }
            match file.read(&mut block)? {
                0 => break,
                read => hash.update(&block[..read]),
            }
        }
        let found: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if found != self.source.sha256 {
            return Ok(Checked::Wrong);
        }
        file.rewind()?;
        Ok(Checked::Good(file))
    }
}

fn plain(options: &mut OpenOptions, path: &Path) -> io::Result<File> {
    let file = options
        .custom_flags(OFlags::NOFOLLOW.bits() as i32)
        .open(path)?;
    let found = file.metadata()?;
    if !found.is_file() || found.uid() != rustix::process::geteuid().as_raw() {
        let refused = "the model's file is no plain file of this account";
        return Err(io::Error::new(io::ErrorKind::InvalidInput, refused));
    }
    Ok(file)
}
