use std::io;
use std::os::fd::{FromRawFd, OwnedFd};

unsafe extern "C" {
    fn syscall(number: i64, ...) -> i64;
}

#[repr(C)]
struct Filter(u16, u8, u8, u32);

#[repr(C)]
struct Program {
    count: u16,
    filters: *const Filter,
}

fn checked(result: i64) -> io::Result<i64> {
    if result < 0 { Err(io::Error::last_os_error()) } else { Ok(result) }
}

pub fn confine() -> io::Result<()> {
    const NO_NEW_PRIVS: i64 = 38;
    const PRCTL: i64 = 157;
    const LANDLOCK_CREATE: i64 = 444;
    const LANDLOCK_RESTRICT: i64 = 446;
    const SECCOMP: i64 = 317;
    const X86_64: u32 = 0xc000003e;
    const DENY: u32 = 0x50001;
    const ALLOW: u32 = 0x7fff0000;
    let rules = [(1_u64 << 15) - 1, 3];
    unsafe {
        checked(syscall(PRCTL, NO_NEW_PRIVS, 1_i64, 0_i64, 0_i64, 0_i64))?;
        let fd = checked(syscall(LANDLOCK_CREATE, rules.as_ptr(), size_of_val(&rules), 0_i64))?;
        let _owned = OwnedFd::from_raw_fd(fd as i32);
        checked(syscall(LANDLOCK_RESTRICT, fd, 0_i64))?;
    }
    let mut code = vec![
        Filter(0x20, 0, 0, 4),
        Filter(0x15, 1, 0, X86_64),
        Filter(0x06, 0, 0, DENY),
        Filter(0x20, 0, 0, 0),
    ];
    let streams = [0, 1, 3, 5, 19, 20];
    let memory = [9, 10, 11, 12, 25, 28];
    let signals = [13, 14, 15, 131];
    let runtime = [24, 35, 39, 60, 96, 186, 202, 228, 230, 231, 318];
    for number in streams.into_iter().chain(memory).chain(signals).chain(runtime) {
        code.push(Filter(0x15, 0, 1, number));
        code.push(Filter(0x06, 0, 0, ALLOW));
    }
    code.push(Filter(0x06, 0, 0, DENY));
    let program = Program { count: code.len() as u16, filters: code.as_ptr() };
    checked(unsafe { syscall(SECCOMP, 1_i64, 0_i64, &program) })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs::File, net::UdpSocket, process::Command};

    #[test]
    fn denies_new_files_sockets_and_processes() {
        File::open("/dev/null").unwrap();
        UdpSocket::bind("127.0.0.1:0").unwrap();
        assert!(Command::new("/usr/bin/true").status().unwrap().success());
        confine().unwrap();
        for denied in [
            File::open("/dev/null").unwrap_err(),
            UdpSocket::bind("127.0.0.1:0").unwrap_err(),
            Command::new("/usr/bin/true").status().unwrap_err(),
        ] {
            assert_eq!(denied.kind(), std::io::ErrorKind::PermissionDenied);
        }
    }
}
