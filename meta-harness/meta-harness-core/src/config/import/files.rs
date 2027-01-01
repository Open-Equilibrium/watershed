use std::fs::File;
use std::io::{self, ErrorKind};
use std::path::Path;

use super::{MAX_ENTRIES, MAX_TEXT, Scan};

const REFUSED: &str = "link, special file or unreadable path";
const LIMIT: &str = "input or traversal limit exceeded";
type Result<T> = std::result::Result<T, &'static str>;

pub(super) struct Folder {
    handle: File,
    #[cfg(windows)]
    path: std::path::PathBuf,
}

#[cfg(unix)]
impl Folder {
    fn open(parent: &File, name: &str, directory: bool) -> io::Result<File> {
        use rustix::fs::{AtFlags, FileType, Mode, OFlags, openat, statat};

        let stat = statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)?;
        let mut flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
        match (directory, FileType::from_raw_mode(stat.st_mode)) {
            (true, FileType::Directory) => flags |= OFlags::DIRECTORY,
            (false, FileType::RegularFile) if stat.st_nlink == 1 => (),
            _ => return Err(io::Error::other(REFUSED)),
        }
        let file = File::from(openat(parent, name, flags, Mode::empty())?);
        let held = rustix::fs::fstat(&file)?;
        if held.st_ino != stat.st_ino
            || held.st_dev != stat.st_dev
            || (!directory && held.st_nlink != 1)
        {
            return Err(io::Error::other(REFUSED));
        }
        Ok(file)
    }

    fn child(&self, name: &str, directory: bool) -> io::Result<Self> {
        Ok(Self {
            handle: Self::open(&self.handle, name, directory)?,
        })
    }

    fn entries(&self) -> io::Result<impl Iterator<Item = Result<String>>> {
        Ok(
            rustix::fs::Dir::read_from(&self.handle)?.filter_map(|entry| {
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(_) => return Some(Err(REFUSED)),
                };
                match entry.file_name().to_str() {
                    Ok("." | "..") => None,
                    Ok(name) => Some(Ok(name.to_owned())),
                    Err(_) => Some(Err("invalid file name")),
                }
            }),
        )
    }
}

#[cfg(windows)]
impl Folder {
    fn child(&self, name: &str, directory: bool) -> io::Result<Self> {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_SHARE_READ,
        };
        let path = self.path.join(name);
        let handle = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&path)?;
        let meta = handle.metadata()?;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
            || meta.is_dir() != directory
            || (!directory
                && (!meta.is_file() || !matches!(crate::platform::file_id(&path), Some((_, 1)))))
        {
            return Err(io::Error::other(REFUSED));
        }
        Ok(Self { handle, path })
    }

    fn entries(&self) -> io::Result<impl Iterator<Item = Result<String>>> {
        Ok(std::fs::read_dir(&self.path)?.map(|e| {
            e.map_err(|_| REFUSED)?
                .file_name()
                .into_string()
                .map_err(|_| "invalid file name")
        }))
    }
}

impl Folder {
    pub(super) fn home(path: &Path) -> Result<Self> {
        let mut parts = path.components();
        if !path.is_absolute() {
            return Err(REFUSED);
        }
        #[cfg(windows)]
        let mut root = std::path::PathBuf::from(parts.next().ok_or(REFUSED)?.as_os_str());
        if parts.next() != Some(std::path::Component::RootDir) {
            return Err(REFUSED);
        }
        #[cfg(windows)]
        let mut folder = {
            use std::os::windows::fs::OpenOptionsExt;
            root.push("\\");
            let handle = File::options()
                .read(true)
                .custom_flags(0x0200_0000)
                .open(&root)
                .map_err(|_| REFUSED)?;
            Self { handle, path: root }
        };
        #[cfg(unix)]
        let mut folder = Self {
            handle: File::open("/").map_err(|_| REFUSED)?,
        };
        for part in parts {
            let std::path::Component::Normal(name) = part else {
                return Err(REFUSED);
            };
            folder = folder
                .child(name.to_str().ok_or(REFUSED)?, true)
                .map_err(|_| REFUSED)?;
        }
        Ok(folder)
    }

    pub(super) fn folder(&self, name: &str) -> Result<Option<Self>> {
        match self.child(name, true) {
            Ok(dir) => Ok(Some(dir)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(_) => Err(REFUSED),
        }
    }

    pub(super) fn names(&self, scan: &mut Scan) -> Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in self.entries().map_err(|_| REFUSED)? {
            scan.remaining = scan.remaining.checked_sub(1).ok_or(LIMIT)?;
            names.push(entry?);
        }
        names.sort();
        Ok(names)
    }

    pub(super) fn read(&self, name: &str, scan: &mut Scan, max: usize) -> Result<Option<String>> {
        let file = match self.child(name, false) {
            Ok(file) => file.handle,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(REFUSED),
        };
        let bytes = plain_files::capped(file, max.min(scan.bytes) as u64)
            .map_err(|_| REFUSED)?
            .ok_or(LIMIT)?;
        scan.bytes -= bytes.len();
        let text = String::from_utf8(bytes).map_err(|_| "not UTF-8 text")?;
        scan.digests.push(crate::hosts::digest(&text));
        Ok(Some(text))
    }

    pub(super) fn skill(
        &self,
        scan: &mut Scan,
        prefix: &str,
        files: &mut std::collections::BTreeMap<String, String>,
    ) -> std::result::Result<(), String> {
        let mut names = self.names(scan)?;
        if prefix.is_empty() {
            let at = names
                .iter()
                .position(|name| name == "SKILL.md")
                .ok_or("missing SKILL.md")?;
            names.swap(0, at);
        }
        for name in names {
            let path = format!("{prefix}{name}");
            if path.len() > 255 || excluded(&name) {
                return Err("excluded or questionable Skill path".into());
            }
            if prefix.matches('/').count() >= 16 || files.len() >= MAX_ENTRIES {
                return Err(LIMIT.into());
            }
            if path != "SKILL.md"
                && let Ok(Some(folder)) = self.folder(&name)
            {
                folder.skill(scan, &format!("{path}/"), files)?;
            } else {
                let text = self.read(&name, scan, MAX_TEXT)?.ok_or(REFUSED)?;
                super::inspect(&path, &text)?;
                files.insert(path, text);
            }
        }
        Ok(())
    }
}

pub(super) fn excluded(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let private = "auth credential token cookie password secret keychain session history backup login memory memories project cache hook private passwd id_rsa id_ed id_dsa id_ecdsa keystore wallet dotenv";
    let parts = "env key keys pem p12 pfx kdbx log logs bak t3 netrc ssh gpg jks crt der har ppk";
    name.starts_with('.')
        || name.ends_with('.')
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        || super::doubtful(name)
        || private
            .split_ascii_whitespace()
            .any(|part| lower.contains(part))
        || lower
            .split(['.', '-', '_'])
            .any(|s| parts.split_ascii_whitespace().any(|part| part == s))
}
