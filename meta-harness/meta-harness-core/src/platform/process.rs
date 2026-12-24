use std::collections::HashMap;
use std::io;
use std::path::PathBuf;

use super::{Process, unknown};

pub(super) struct Held {
    pub parent: i32,
    pub group: i32,
    pub started: u64,
    pub own: bool,
}

pub(crate) fn process(pid: u32) -> Result<Option<Process>, String> {
    let read = || {
        let Some(held) = os::held(number(pid)?)? else {
            return Ok(None);
        };
        os::identity(held.started).map(Some)
    };
    read().map_err(|e: io::Error| unknown(pid, e))
}

pub(crate) fn image(pid: u32) -> Result<Option<PathBuf>, String> {
    let read = || os::image(number(pid)?);
    read().map_err(|e| unknown(pid, e))
}

fn number(pid: u32) -> io::Result<i32> {
    i32::try_from(pid).map_err(io::Error::other)
}

pub(super) fn all() -> HashMap<i32, Held> {
    os::numbers()
        .into_iter()
        .filter_map(|pid| Some((pid, os::held(pid).ok()??)))
        .collect()
}

#[cfg(not(target_os = "macos"))]
pub(super) use os::parse;

#[cfg(not(target_os = "macos"))]
mod os {
    use std::io;
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::os::unix::fs::MetadataExt;
    use std::path::PathBuf;
    use std::time::{Duration, UNIX_EPOCH};

    use super::{Held, Process};

    pub(super) fn numbers() -> Vec<i32> {
        let listed = std::fs::read_dir("/proc").into_iter().flatten().flatten();
        listed
            .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
            .collect()
    }

    pub(super) fn held(pid: i32) -> io::Result<Option<Held>> {
        let folder = PathBuf::from(format!("/proc/{pid}"));
        let read = || {
            let own = folder.metadata()?.uid() == rustix::process::geteuid().as_raw();
            parse(&std::fs::read(folder.join("stat"))?, own)
        };
        unless_gone(read())
    }

    pub(in crate::platform) fn parse(stat: &[u8], own: bool) -> io::Result<Option<Held>> {
        let malformed = || io::Error::other("its state cannot be read");
        let name_ends = stat.iter().rposition(|byte| *byte == b')');
        let fields = &stat[name_ends.ok_or_else(malformed)? + 1..];
        let fields = std::str::from_utf8(fields).map_err(io::Error::other)?;
        let fields: Vec<&str> = fields.split_whitespace().collect();
        if let Some(&("Z" | "X")) = fields.first() {
            return Ok(None);
        }
        let held = || {
            Some(Held {
                parent: fields.get(1)?.parse().ok()?,
                group: fields.get(2)?.parse().ok()?,
                started: fields.get(19)?.parse().ok()?,
                own,
            })
        };
        held().map(Some).ok_or_else(malformed)
    }

    pub(super) fn identity(ticks: u64) -> io::Result<Process> {
        const TICKS: u64 = 100;
        let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id")?;
        let stat = std::fs::read("/proc/stat")?;
        let booted: Option<u64> = String::from_utf8_lossy(&stat)
            .lines()
            .find_map(|line| line.strip_prefix("btime "))
            .and_then(|seconds| seconds.trim().parse().ok());
        let booted = booted.ok_or_else(|| io::Error::other("the start of Linux is unknown"))?;
        let since = Duration::from_secs(booted) + Duration::from_millis(ticks * 1000 / TICKS);
        Ok(Process {
            mark: format!("{}:{ticks}", boot.trim()),
            started: UNIX_EPOCH + since,
        })
    }

    pub(super) fn image(pid: i32) -> io::Result<Option<PathBuf>> {
        let image = match std::fs::read_link(format!("/proc/{pid}/exe")) {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => return Ok(None),
            read => unless_gone(read.map(Some))?,
        };
        Ok(image.map(|image| {
            let bytes = image.as_os_str().as_bytes();
            let bytes = bytes.strip_suffix(b" (deleted)").unwrap_or(bytes);
            std::ffi::OsString::from_vec(bytes.to_vec()).into()
        }))
    }

    fn unless_gone<T>(read: io::Result<Option<T>>) -> io::Result<Option<T>> {
        let gone = rustix::io::Errno::SRCH.raw_os_error();
        match read {
            Err(e) if e.kind() == io::ErrorKind::NotFound || e.raw_os_error() == Some(gone) => {
                Ok(None)
            }
            read => read,
        }
    }
}

#[cfg(target_os = "macos")]
pub(super) use os::info;

#[cfg(target_os = "macos")]
mod os {
    use std::io;
    use std::os::unix::ffi::OsStringExt;
    use std::path::PathBuf;
    use std::time::{Duration, UNIX_EPOCH};

    use super::{Held, Process};

    pub(in crate::platform) fn info<T>(pid: i32, flavor: i32, into: &mut [T]) -> usize {
        let size = i32::try_from(std::mem::size_of_val(into)).unwrap_or(0);
        let read = unsafe { libc::proc_pidinfo(pid, flavor, 0, into.as_mut_ptr().cast(), size) };
        usize::try_from(read).unwrap_or(0) / std::mem::size_of::<T>()
    }

    pub(super) fn numbers() -> Vec<i32> {
        let mut pids = vec![0i32; 16_384];
        let size = i32::try_from(std::mem::size_of_val(&pids[..])).unwrap_or(0);
        let found = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), size) };
        pids.truncate(usize::try_from(found).unwrap_or(0));
        pids
    }

    pub(super) fn held(pid: i32) -> io::Result<Option<Held>> {
        let mut held: [libc::proc_bsdinfo; 1] = unsafe { std::mem::zeroed() };
        if info(pid, libc::PROC_PIDTBSDINFO, &mut held) == 0 {
            return of_nobody(io::Error::last_os_error());
        }
        let [held] = held;
        if held.pbi_status == libc::SZOMB {
            return Ok(None);
        }
        Ok(Some(Held {
            parent: i32::try_from(held.pbi_ppid).map_err(io::Error::other)?,
            group: i32::try_from(held.pbi_pgid).map_err(io::Error::other)?,
            started: held.pbi_start_tvsec * 1_000_000 + held.pbi_start_tvusec,
            own: held.pbi_uid == rustix::process::geteuid().as_raw(),
        }))
    }

    pub(super) fn identity(micros: u64) -> io::Result<Process> {
        Ok(Process {
            mark: micros.to_string(),
            started: UNIX_EPOCH + Duration::from_micros(micros),
        })
    }

    pub(super) fn image(pid: i32) -> io::Result<Option<PathBuf>> {
        let mut path = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        let size = path.len() as u32;
        let read = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), size) };
        let Ok(length @ 1..) = usize::try_from(read) else {
            return of_nobody(io::Error::last_os_error());
        };
        path.truncate(length);
        Ok(Some(std::ffi::OsString::from_vec(path).into()))
    }

    fn of_nobody<T>(error: io::Error) -> io::Result<Option<T>> {
        match error.raw_os_error() {
            Some(libc::ESRCH | libc::EPERM) => Ok(None),
            _ => Err(error),
        }
    }
}
