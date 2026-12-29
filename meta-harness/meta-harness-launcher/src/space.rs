use std::io;
use std::path::Path;

use crate::copies::databases;

const MEGABYTE: u64 = 1_000_000;

pub fn size_of_databases(folder: &Path) -> Result<u64, String> {
    let mut size = 0;
    for file in databases(folder)? {
        let there = file
            .metadata()
            .map_err(|e| format!("Could not read {}: {e}", file.display()))?;
        size += there.len();
    }
    Ok(size)
}

pub fn check_space(needs: &[(&Path, u64)]) -> Result<(), String> {
    let mut volumes = Vec::new();
    for (folder, _) in needs {
        let failed = |e| {
            let folder = folder.display();
            format!("Could not ask how much space is free in {folder}: {e}")
        };
        volumes.push(volume(folder).map_err(failed)?);
    }
    for ((folder, _), (there, free)) in needs.iter().zip(&volumes) {
        let needed = needs.iter().zip(&volumes);
        let needed = needed.filter(|(_, (volume, _))| volume == there);
        let needed: u64 = needed.map(|((_, size), _)| size).sum();
        if needed > *free {
            return Err(format!(
                "The update needs {} MB on the disk of {}, but only {} MB are free. Nothing was \
                 downloaded or changed. Free some space and update again.",
                needed.div_ceil(MEGABYTE),
                folder.display(),
                free / MEGABYTE
            ));
        }
    }
    Ok(())
}

#[cfg(unix)]
fn volume(folder: &Path) -> io::Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let there = rustix::fs::statvfs(folder)?;
    let free = there.f_bavail.saturating_mul(there.f_frsize);
    Ok((folder.metadata()?.dev(), free))
}

#[cfg(windows)]
fn volume(folder: &Path) -> io::Result<(std::ffi::OsString, u64)> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let place = folder.canonicalize()?;
    let drive = place.components().next().ok_or(io::ErrorKind::NotFound)?;
    let wide: Vec<u16> = place.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    let none = std::ptr::null_mut();
    if unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, none, none) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((drive.as_os_str().to_owned(), free))
}
