use std::fs::{File, OpenOptions};
use std::io::{Error, Read, Result};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Follow,
    Refuse,
}

pub fn open(options: &mut OpenOptions, path: &Path, link: Link) -> Result<Option<File>> {
    #[cfg(unix)]
    {
        use rustix::fs::OFlags;
        let refused = match link {
            Link::Follow => OFlags::empty(),
            Link::Refuse => OFlags::NOFOLLOW,
        };
        let flags = (OFlags::NONBLOCK | refused).bits() as i32;
        std::os::unix::fs::OpenOptionsExt::custom_flags(options, flags);
    }
    #[cfg(windows)]
    if link == Link::Refuse {
        std::os::windows::fs::OpenOptionsExt::custom_flags(options, 0x0020_0000);
    }
    let file = options.open(path)?;
    Ok(file.metadata()?.is_file().then_some(file))
}

pub fn read(path: &Path, link: Link) -> Result<Option<File>> {
    open(OpenOptions::new().read(true), path, link)
}

pub fn capped(file: File, most: u64) -> Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    if file.metadata()?.len() <= most {
        file.take(most + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 <= most {
            return Ok(Some(bytes));
        }
    }
    Ok(None)
}

pub fn replace(
    path: &Path,
    private: bool,
    fill: impl FnOnce(&Path, &mut File) -> Result<()>,
) -> Result<()> {
    replace_through(&temporary(path)?, path, private, fill)
}

fn temporary(path: &Path) -> Result<std::path::PathBuf> {
    let mut random = [0; 8];
    getrandom::fill(&mut random).map_err(Error::other)?;
    let unfinished = format!(".{:016x}.unfinished", u64::from_ne_bytes(random));
    Ok(path.with_file_name(unfinished))
}

pub fn replace_through(
    unfinished: &Path,
    path: &Path,
    private: bool,
    fill: impl FnOnce(&Path, &mut File) -> Result<()>,
) -> Result<()> {
    write_through(unfinished, private, fill, || {
        std::fs::rename(unfinished, path)
    })?;
    sync_entry(path)
}

pub fn save(path: &Path, fill: impl FnOnce(&mut File) -> Result<()>) -> Result<()> {
    save_with(path, fill, |from, to| std::fs::hard_link(from, to))
}

fn save_with(
    path: &Path,
    fill: impl FnOnce(&mut File) -> Result<()>,
    link: impl FnOnce(&Path, &Path) -> Result<()>,
) -> Result<()> {
    let writable = || {
        open(OpenOptions::new().write(true), path, Link::Refuse)?
            .ok_or_else(|| Error::other("not a regular file"))?
            .metadata()
    };
    let before = match writable() {
        Ok(info) => Some(info),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let unfinished = temporary(path)?;
    write_through(
        &unfinished,
        before.is_some(),
        |_, file| {
            fill(file)?;
            #[cfg(unix)]
            if let Some(info) = &before {
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(std::fs::Permissions::from_mode(
                    info.permissions().mode() & 0o777,
                ))?;
            }
            Ok(())
        },
        || {
            if let Some(info) = &before {
                let now = writable()?;
                if !unchanged(info, &now)? {
                    return Err(Error::other("file changed while saving"));
                }
                std::fs::rename(&unfinished, path)
            } else {
                if let Err(error) = link(&unfinished, path) {
                    if error.kind() == std::io::ErrorKind::AlreadyExists {
                        return Err(error);
                    }
                    copy_new(path, File::open(&unfinished)?)?;
                }
                std::fs::remove_file(&unfinished)
            }
        },
    )?;
    sync_entry(path)
}

fn unchanged(before: &std::fs::Metadata, now: &std::fs::Metadata) -> Result<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let stamp = |m: &std::fs::Metadata| (m.dev(), m.ino(), m.ctime(), m.ctime_nsec());
        if stamp(before) != stamp(now) {
            return Ok(false);
        }
    }
    Ok(before.len() == now.len() && before.modified()? == now.modified()?)
}

fn create(path: &Path, private: bool) -> Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, if private { 0o600 } else { 0o666 });
    options.open(path)
}

fn copy_new(path: &Path, mut source: impl Read) -> Result<()> {
    let mut target = create(path, false)?;
    let result = std::io::copy(&mut source, &mut target).and_then(|_| target.sync_all());
    if result.is_err()
        && target
            .metadata()
            .and_then(|file| unchanged(&file, &path.symlink_metadata()?))
            .unwrap_or(false)
    {
        let _ = std::fs::remove_file(path);
    }
    result
}

fn write_through(
    unfinished: &Path,
    private: bool,
    fill: impl FnOnce(&Path, &mut File) -> Result<()>,
    install: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let mut file = create(unfinished, private)?;
    let filled = fill(unfinished, &mut file).and_then(|()| file.sync_all());
    drop(file);
    let replaced = filled.and_then(|()| install());
    if replaced.is_err() {
        let _ = std::fs::remove_file(unfinished);
    }
    replaced
}

pub fn sync_entry(path: &Path) -> Result<()> {
    let folder = path.parent().filter(|dir| !dir.as_os_str().is_empty());
    sync_folder(folder.unwrap_or(Path::new(".")))
}

pub fn sync_folder(folder: &Path) -> Result<()> {
    if cfg!(unix) {
        File::open(folder)?.sync_all()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
