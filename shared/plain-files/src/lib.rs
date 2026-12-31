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
    let mut random = [0; 8];
    getrandom::fill(&mut random).map_err(Error::other)?;
    let unfinished = format!(".{:016x}.unfinished", u64::from_ne_bytes(random));
    replace_through(&path.with_file_name(unfinished), path, private, fill)
}

pub fn replace_through(
    unfinished: &Path,
    path: &Path,
    private: bool,
    fill: impl FnOnce(&Path, &mut File) -> Result<()>,
) -> Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, if private { 0o600 } else { 0o666 });
    let mut file = options.open(unfinished)?;
    let filled = fill(unfinished, &mut file).and_then(|()| file.sync_all());
    drop(file);
    let replaced = filled.and_then(|()| std::fs::rename(unfinished, path));
    if replaced.is_err() {
        let _ = std::fs::remove_file(unfinished);
    }
    replaced.and_then(|()| sync_entry(path))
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
