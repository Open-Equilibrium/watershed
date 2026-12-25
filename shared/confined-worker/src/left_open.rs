use std::collections::BTreeSet;

use rustix::{
    fd::{AsRawFd, RawFd},
    fs::{Dir, Mode, OFlags, open},
    io::{Result, close},
};

pub fn close_what_the_host_left_open() -> Result<()> {
    let files = match left_open() {
        Ok((_list, files)) => files,
        Err(refused) => known_to_the_kernel().ok_or(refused)?,
    };
    for file in files {
        unsafe { close(file) };
    }
    Ok(())
}

fn left_open() -> Result<(Dir, BTreeSet<RawFd>)> {
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let mut list = Dir::new(open("/dev/fd", flags, Mode::empty())?)?;
    let mut files = BTreeSet::new();
    while let Some(file) = list.read() {
        files.extend(file?.file_name().to_string_lossy().parse::<RawFd>());
    }
    let own = list.fd()?.as_raw_fd();
    files.retain(|file| *file > 2 && *file != own);
    Ok((list, files))
}

#[cfg(target_os = "macos")]
fn known_to_the_kernel() -> Option<BTreeSet<RawFd>> {
    const SIZE: usize = size_of::<libc::proc_fdinfo>();
    let own = std::process::id().try_into().ok()?;
    let nothing = libc::proc_fdinfo {
        proc_fd: 0,
        proc_fdtype: 0,
    };
    let mut room = 64;
    loop {
        let mut files = vec![nothing; room];
        let bytes = i32::try_from(room * SIZE).ok()?;
        let into = files.as_mut_ptr().cast();
        let filled = unsafe { libc::proc_pidinfo(own, libc::PROC_PIDLISTFDS, 0, into, bytes) };
        let filled = usize::try_from(filled).ok().filter(|filled| *filled > 0)? / SIZE;
        if filled < room {
            let files = files[..filled].iter().map(|file| file.proc_fd);
            return Some(files.filter(|file| *file > 2).collect());
        }
        room *= 2;
    }
}

#[cfg(not(target_os = "macos"))]
fn known_to_the_kernel() -> Option<BTreeSet<RawFd>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_host_left_open_leaves_out_the_list_itself() {
        let inherited = open("/etc/hosts", OFlags::RDONLY, Mode::empty()).unwrap();
        let (list, files) = left_open().unwrap();
        assert!(files.contains(&inherited.as_raw_fd()), "{files:?}");
        assert!(!files.contains(&list.fd().unwrap().as_raw_fd()));
        assert!(files.iter().all(|file| *file > 2), "{files:?}");
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn the_kernel_names_every_open_file_where_the_folder_of_them_cannot_be_read() {
        let open = || open("/etc/hosts", OFlags::RDONLY, Mode::empty()).unwrap();
        let inherited: Vec<_> = (0..200).map(|_| open()).collect();
        let files = known_to_the_kernel().unwrap();
        for file in &inherited {
            assert!(files.contains(&file.as_raw_fd()), "{files:?}");
        }
        assert!(files.iter().all(|file| *file > 2), "{files:?}");
    }
}
