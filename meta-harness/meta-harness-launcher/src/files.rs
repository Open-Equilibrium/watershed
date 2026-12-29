use std::fs::{self, File};
use std::io;
use std::path::{Component, Path, PathBuf};

pub(crate) const BUNDLE_INFO: &str = "bundle-info";

pub(crate) enum Step<'a> {
    CreateFolder(&'a Path),
    Copy { from: &'a Path, to: &'a Path },
    Write { file: &'a Path, bytes: &'a [u8] },
    Rename { from: &'a Path, to: &'a Path },
    RemoveFile(&'a Path),
    RemoveFolder(&'a Path),
    Flush(&'a Path),
    Commit(&'a Path),
}

impl Step<'_> {
    pub fn take(self) -> io::Result<()> {
        #[cfg(test)]
        crate::tests::disk::before(&self)?;
        match self {
            Self::CreateFolder(folder) => fs::create_dir(folder),
            Self::Copy { from, to } => fs::copy(from, to).map(drop),
            Self::Write { file, bytes } => fs::write(file, bytes),
            Self::Rename { from, to } => rename(from, to),
            Self::RemoveFile(file) => remove_file(file),
            Self::RemoveFolder(folder) => fs::remove_dir(folder),
            Self::Flush(path) => flush(path),
            Self::Commit(path) => commit(path),
        }
    }
}

#[cfg(unix)]
pub fn is_program(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|there| there.is_file() && there.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
pub fn is_program(path: &Path) -> bool {
    path.is_file()
}

#[cfg(unix)]
fn flush(path: &Path) -> io::Result<()> {
    Ok(rustix::fs::fsync(File::open(path)?)?)
}

#[cfg(not(unix))]
fn flush(path: &Path) -> io::Result<()> {
    commit(path)
}

fn commit(path: &Path) -> io::Result<()> {
    if cfg!(windows) && path.is_dir() {
        return Ok(());
    }
    File::options()
        .read(true)
        .write(cfg!(windows))
        .open(path)?
        .sync_all()
}

#[cfg(not(windows))]
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    fs::rename(from, to)
}

#[cfg(windows)]
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    const ACCESS_DENIED: i32 = 5;
    const SHARING_VIOLATION: i32 = 32;
    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };
    let wide = |path: &Path| -> io::Result<Vec<u16>> {
        let folder = path.parent().ok_or(io::ErrorKind::NotFound)?;
        let path = folder
            .canonicalize()?
            .join(path.file_name().unwrap_or_default());
        Ok(path.as_os_str().encode_wide().chain([0]).collect())
    };
    let (from, to) = (wide(from)?, wide(to)?);
    let flags = MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH;
    let mut tries = 3000;
    loop {
        if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), flags) } != 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        tries -= 1;
        if tries == 0
            || !matches!(
                error.raw_os_error(),
                Some(ACCESS_DENIED | SHARING_VIOLATION)
            )
        {
            return Err(error);
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[cfg(not(windows))]
fn remove_file(file: &Path) -> io::Result<()> {
    fs::remove_file(file)
}

#[cfg(windows)]
fn remove_file(file: &Path) -> io::Result<()> {
    fs::remove_file(file).or_else(|error| {
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).expect("the operating system provides random bytes");
        let name = format!("meta-removed-{:016x}.exe", u64::from_le_bytes(random));
        fs::rename(file, std::env::temp_dir().join(name)).map_err(|_| error)
    })
}

pub(crate) fn is_missing(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::NotFound
}

pub(crate) fn there(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match path.symlink_metadata() {
        Ok(there) => Ok(Some(there)),
        Err(error) if is_missing(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) fn create_folders(folder: &Path) -> io::Result<()> {
    if folder.is_dir() {
        return Ok(());
    }
    let parent = folder.parent().ok_or(io::ErrorKind::NotFound)?;
    create_folders(parent)?;
    Step::CreateFolder(folder).take()?;
    Step::Flush(parent).take()
}

pub fn write_record(file: &Path, bytes: &[u8]) -> io::Result<()> {
    write_durably(file, bytes, |_| Ok(()), || {})
}

pub(crate) fn write_durably(
    file: &Path,
    bytes: &[u8],
    check: impl FnOnce(&Path) -> io::Result<()>,
    renamed: impl FnOnce(),
) -> io::Result<()> {
    let next = file.with_extension("next");
    Step::Write { file: &next, bytes }.take()?;
    Step::Commit(&next).take()?;
    check(&next)?;
    rename_durably(&next, file, renamed)
}

pub fn rename_durably(from: &Path, to: &Path, renamed: impl FnOnce()) -> io::Result<()> {
    let folder = to.parent().ok_or(io::ErrorKind::NotFound)?;
    Step::Rename { from, to }.take()?;
    renamed();
    Step::Commit(folder).take()
}

pub(crate) fn entries(folder: &Path) -> io::Result<Vec<fs::DirEntry>> {
    let mut entries = fs::read_dir(folder)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    Ok(entries)
}

pub(crate) fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    for entry in entries(from)? {
        let (from, to) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type()?;
        if kind.is_dir() {
            Step::CreateFolder(&to).take()?;
            copy_tree(&from, &to)?;
        } else if kind.is_file() && entry.file_name() == BUNDLE_INFO && to.is_file() {
        } else if kind.is_file() {
            Step::Copy {
                from: &from,
                to: &to,
            }
            .take()?;
        } else {
            return Err(io::Error::other(format!(
                "{} is neither a file nor a folder, so this is not a Meta-Harness download",
                from.display()
            )));
        }
    }
    Ok(())
}

pub(crate) fn flush_tree(folder: &Path) -> io::Result<()> {
    for entry in entries(folder)? {
        if entry.file_type()?.is_dir() {
            flush_tree(&entry.path())?;
        } else {
            Step::Flush(&entry.path()).take()?;
        }
    }
    Step::Flush(folder).take()
}

pub fn real_place(path: &Path) -> PathBuf {
    let mut place = PathBuf::new();
    for part in std::path::absolute(path)
        .as_deref()
        .unwrap_or(path)
        .components()
    {
        match part {
            Component::ParentDir => {
                place.pop();
            }
            Component::Prefix(_) => place.push(part),
            _ => {
                place.push(part);
                if let Ok(real) = place.canonicalize() {
                    place = real;
                }
            }
        }
    }
    place
}

pub fn this_program() -> Result<PathBuf, String> {
    std::env::current_exe()
        .and_then(|program| program.canonicalize())
        .map(plain)
        .map_err(|e| format!("Could not find this program: {e}"))
}

pub(crate) fn plain(path: PathBuf) -> PathBuf {
    let on_a_drive = |rest: &&str| rest.as_bytes().get(1) == Some(&b':');
    let rest = path.to_str().and_then(|path| path.strip_prefix(r"\\?\"));
    rest.filter(on_a_drive).map(PathBuf::from).unwrap_or(path)
}

pub(crate) fn is_placed(folder: &Path, mark: &str) -> io::Result<bool> {
    Ok(folder.join(mark).is_file() || entries(folder)?.is_empty())
}

pub(crate) fn remove_tree(folder: &Path, mark: &str) -> io::Result<()> {
    let mut last: Option<PathBuf> = None;
    for entry in entries(folder)? {
        if entry.file_type()?.is_dir() {
            remove_tree(&entry.path(), mark)?;
        } else if entry.file_name() == mark {
            last = Some(entry.path());
        } else {
            Step::RemoveFile(&entry.path()).take()?;
        }
    }
    if let Some(last) = last {
        Step::RemoveFile(&last).take()?;
    }
    Step::RemoveFolder(folder).take()
}

pub(crate) fn unless_missing(done: io::Result<()>) -> io::Result<()> {
    match done {
        Err(error) if !is_missing(&error) => Err(error),
        _ => Ok(()),
    }
}
