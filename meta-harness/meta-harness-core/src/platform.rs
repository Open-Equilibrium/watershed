use std::path::Path;

#[cfg(unix)]
mod leftover;
#[cfg(unix)]
mod process;

#[cfg(unix)]
pub(crate) use leftover::end_leftovers;
#[cfg(unix)]
pub(crate) use process::{image, process};

#[cfg(windows)]
pub(crate) fn end_leftovers(_variable: &std::ffi::OsStr, _t3: Option<u32>) {}

#[cfg(unix)]
pub(crate) fn wait_unreaped(child: &mut std::process::Child) {
    use rustix::process::{Pid, WaitId, WaitIdOptions, waitid};
    let options = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT;
    let pid = Pid::from_child(child);
    loop {
        match waitid(WaitId::Pid(pid), options) {
            Ok(Some(told)) if told.exited() || told.killed() || told.dumped() => return,
            Ok(_) => std::thread::sleep(std::time::Duration::from_millis(50)),
            Err(rustix::io::Errno::INTR) => {}
            Err(_) => {
                let _ = child.wait();
                return;
            }
        }
    }
}

#[cfg(windows)]
pub(crate) fn wait_unreaped(child: &mut std::process::Child) {
    let _ = child.wait();
}

#[cfg(unix)]
pub fn owner_only(path: &Path, folder: bool) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let mode = if folder { 0o700 } else { 0o600 };
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .map_err(|e| format!("Could not protect {}: {e}", path.display()))
}

#[cfg(windows)]
pub fn owner_only(path: &Path, folder: bool) -> Result<(), String> {
    windows::owner_only(path, folder)
        .map_err(|code| format!("Could not protect {}: Windows error {code}", path.display()))
}

#[cfg(unix)]
fn signal_tree(pid: u32, how: rustix::process::Signal) {
    if let Some(pid) = i32::try_from(pid)
        .ok()
        .and_then(rustix::process::Pid::from_raw)
        && rustix::process::kill_process_group(pid, how).is_err()
    {
        let _ = rustix::process::kill_process(pid, how);
    }
}

#[cfg(unix)]
pub(crate) fn terminate(pid: u32) {
    signal_tree(pid, rustix::process::Signal::TERM);
}

#[cfg(unix)]
pub(crate) fn kill_rest(pid: u32) {
    if let Some(pid) = i32::try_from(pid)
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    {
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
}

#[cfg(windows)]
pub(crate) fn kill_rest(_pid: u32) {}

#[cfg(windows)]
pub(crate) fn terminate(pid: u32) {
    windows::terminate(pid);
}

#[cfg(unix)]
pub(crate) fn kill(pid: u32) {
    signal_tree(pid, rustix::process::Signal::KILL);
}

#[cfg(windows)]
pub(crate) use terminate as kill;

#[cfg(unix)]
pub(crate) fn hold(file: &Path) -> std::io::Result<Option<std::fs::File>> {
    let file = std::fs::File::options().read(true).write(true).open(file)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(error)) => Err(error),
    }
}

#[cfg(windows)]
pub(crate) fn hold(file: &Path) -> std::io::Result<Option<std::fs::File>> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION;
    let alone = std::fs::File::options().read(true).share_mode(0).open(file);
    match alone {
        Ok(file) => Ok(Some(file)),
        Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) => Ok(None),
        Err(e) => Err(e),
    }
}

pub(crate) struct Process {
    pub mark: String,
    pub started: std::time::SystemTime,
}

#[cfg(windows)]
pub(crate) fn process(pid: u32) -> Result<Option<Process>, String> {
    let started = windows::started(pid).map_err(|code| unknown(pid, format!("error {code}")))?;
    Ok(started.map(|(ticks, started)| Process {
        mark: ticks.to_string(),
        started,
    }))
}

#[cfg(windows)]
pub(crate) fn image(pid: u32) -> Result<Option<std::path::PathBuf>, String> {
    windows::image(pid).map_err(|code| unknown(pid, format!("error {code}")))
}

fn unknown(pid: u32, reason: impl std::fmt::Display) -> String {
    format!("Could not find out what process {pid} is: {reason}.")
}

#[cfg(unix)]
pub(crate) struct Tree;

#[cfg(unix)]
pub(crate) fn hold_tree(_pid: u32) -> Option<Tree> {
    Some(Tree)
}

#[cfg(windows)]
pub(crate) use windows::Tree;

#[cfg(windows)]
pub(crate) fn hold_tree(pid: u32) -> Option<Tree> {
    windows::hold_tree(pid)
}

pub(crate) struct Running {
    pub pid: Option<u32>,
    _tree: Option<Tree>,
}

impl Running {
    pub(crate) fn of(child: &tokio::process::Child) -> Self {
        let pid = child.id();
        Self {
            pid,
            _tree: pid.and_then(hold_tree),
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(pid) = self.pid {
            kill(pid);
        }
    }
}

#[cfg(unix)]
pub(crate) fn program(name: &str) -> std::path::PathBuf {
    name.into()
}

#[cfg(windows)]
pub(crate) fn program(name: &str) -> std::path::PathBuf {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let endings = std::env::var("PATHEXT").unwrap_or_else(|_| ".EXE;.CMD;.BAT".to_owned());
    let given = Path::new(name);
    if given.extension().is_some() {
        return given.into();
    }
    let bare = given.components().count() == 1;
    let dirs = std::env::split_paths(&path).filter(|dir| bare && dir.is_absolute());
    dirs.map(|dir| dir.join(name))
        .chain((!bare).then(|| given.to_owned()))
        .flat_map(|base| {
            let named = |ending: &str| base.with_extension(ending.trim_start_matches('.'));
            endings.split(';').map(named).collect::<Vec<_>>()
        })
        .find(|candidate| candidate.is_file())
        .unwrap_or_else(|| given.to_owned())
}

#[cfg(windows)]
pub(crate) fn junction(path: &Path, target: &Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    let made = std::process::Command::new("cmd")
        .raw_arg("/D /V:ON /C mklink /J \"!META_LINK!\" \"!META_TARGET!\"")
        .env("META_LINK", path)
        .env("META_TARGET", target)
        .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
        .output()?;
    if made.status.success() {
        return Ok(());
    }
    let reason = String::from_utf8_lossy(&made.stderr).trim().to_owned();
    Err(std::io::Error::other(reason))
}

pub(crate) fn file_identity(path: &Path) -> Option<(u64, u64)> {
    file_id(path).map(|(file, _)| file)
}

pub(crate) fn same_file(one: &Path, other: &Path) -> bool {
    file_identity(one).is_some_and(|file| file_identity(other) == Some(file))
}

pub(crate) fn hard_linked(path: &Path) -> bool {
    file_id(path).is_some_and(|(_, names)| names > 1)
}

#[cfg(unix)]
fn file_id(path: &Path) -> Option<((u64, u64), u64)> {
    use std::os::unix::fs::MetadataExt;
    let held = std::fs::symlink_metadata(path).ok()?;
    held.is_file()
        .then(|| ((held.dev(), held.ino()), held.nlink()))
}

#[cfg(windows)]
fn file_id(path: &Path) -> Option<((u64, u64), u64)> {
    let held = std::fs::symlink_metadata(path).ok()?;
    held.is_file().then(|| windows::file_id(path))?
}

#[cfg(windows)]
mod windows {
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};

    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, LocalFree};
    use windows_sys::Win32::Security::Authorization::{
        EXPLICIT_ACCESS_W, GRANT_ACCESS, SE_FILE_OBJECT, SetEntriesInAclW, SetNamedSecurityInfoW,
        TRUSTEE_IS_SID, TRUSTEE_IS_USER, TRUSTEE_W,
    };
    use windows_sys::Win32::Security::{
        ACL, DACL_SECURITY_INFORMATION, GetTokenInformation, NO_INHERITANCE, OBJECT_INHERIT_ACE,
        PROTECTED_DACL_SECURITY_INFORMATION, SUB_CONTAINERS_AND_OBJECTS_INHERIT, TOKEN_QUERY,
        TOKEN_USER, TokenUser,
    };
    use windows_sys::Win32::Storage::FileSystem::FILE_ALL_ACCESS;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA, PROCESS_TERMINATE,
        QueryFullProcessImageNameW, TerminateProcess,
    };

    struct Handle(HANDLE);

    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    fn open(pid: u32, access: u32) -> Result<Handle, u32> {
        let process = unsafe { OpenProcess(access, 0, pid) };
        if process.is_null() {
            return Err(unsafe { GetLastError() });
        }
        Ok(Handle(process))
    }

    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain(Some(0)).collect()
    }

    fn user() -> Result<Vec<u8>, u32> {
        unsafe {
            let mut token: HANDLE = std::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return Err(GetLastError());
            }
            let token = Handle(token);
            let mut size = 0u32;
            GetTokenInformation(token.0, TokenUser, std::ptr::null_mut(), 0, &mut size);
            let mut buffer = vec![0u8; size as usize];
            if GetTokenInformation(
                token.0,
                TokenUser,
                buffer.as_mut_ptr().cast(),
                size,
                &mut size,
            ) == 0
            {
                return Err(GetLastError());
            }
            Ok(buffer)
        }
    }

    pub(super) fn owner_only(path: &Path, folder: bool) -> Result<(), u32> {
        let token = user()?;
        unsafe {
            let owner = &*(token.as_ptr().cast::<TOKEN_USER>());
            let access = EXPLICIT_ACCESS_W {
                grfAccessPermissions: FILE_ALL_ACCESS,
                grfAccessMode: GRANT_ACCESS,
                grfInheritance: if folder {
                    SUB_CONTAINERS_AND_OBJECTS_INHERIT | OBJECT_INHERIT_ACE
                } else {
                    NO_INHERITANCE
                },
                Trustee: TRUSTEE_W {
                    pMultipleTrustee: std::ptr::null_mut(),
                    MultipleTrusteeOperation: 0,
                    TrusteeForm: TRUSTEE_IS_SID,
                    TrusteeType: TRUSTEE_IS_USER,
                    ptstrName: owner.User.Sid.cast(),
                },
            };
            let mut acl: *mut ACL = std::ptr::null_mut();
            let made = SetEntriesInAclW(1, &access, std::ptr::null(), &mut acl);
            if made != 0 {
                return Err(made);
            }
            let name = wide(path);
            let set = SetNamedSecurityInfoW(
                name.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                acl,
                std::ptr::null(),
            );
            LocalFree(acl.cast());
            if set == 0 { Ok(()) } else { Err(set) }
        }
    }

    pub(crate) struct Tree(Handle);

    unsafe impl Send for Tree {}
    unsafe impl Sync for Tree {}

    pub(super) fn hold_tree(pid: u32) -> Option<Tree> {
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return None;
            }
            let job = Handle(job);
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                u32::try_from(std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>()).ok()?,
            ) == 0
            {
                return None;
            }
            let process = open(pid, PROCESS_TERMINATE | PROCESS_SET_QUOTA).ok()?;
            (AssignProcessToJobObject(job.0, process.0) != 0).then_some(Tree(job))
        }
    }

    pub(super) fn terminate(pid: u32) {
        if let Ok(process) = open(pid, PROCESS_TERMINATE) {
            unsafe {
                TerminateProcess(process.0, 1);
            }
        }
    }

    fn look_at(pid: u32) -> Result<Option<Handle>, u32> {
        use windows_sys::Win32::Foundation::{
            ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, STILL_ACTIVE,
        };
        use windows_sys::Win32::System::Threading::GetExitCodeProcess;
        let process = match open(pid, PROCESS_QUERY_LIMITED_INFORMATION) {
            Ok(process) => process,
            Err(ERROR_ACCESS_DENIED | ERROR_INVALID_PARAMETER) => return Ok(None),
            Err(code) => return Err(code),
        };
        let mut code = 0;
        if unsafe { GetExitCodeProcess(process.0, &mut code) } == 0 {
            return Err(unsafe { GetLastError() });
        }
        Ok((code == STILL_ACTIVE as u32).then_some(process))
    }

    pub(super) fn started(pid: u32) -> Result<Option<(u64, std::time::SystemTime)>, u32> {
        use windows_sys::Win32::Foundation::FILETIME;
        use windows_sys::Win32::System::Threading::GetProcessTimes;
        const UNIX_EPOCH_IN_TICKS: u64 = 116_444_736_000_000_000;
        let Some(process) = look_at(pid)? else {
            return Ok(None);
        };
        unsafe {
            let mut times: [FILETIME; 4] = std::mem::zeroed();
            let [created, exited, kernel, user] = &mut times;
            if GetProcessTimes(process.0, created, exited, kernel, user) == 0 {
                return Err(GetLastError());
            }
            let ticks =
                (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
            let since = ticks
                .saturating_sub(UNIX_EPOCH_IN_TICKS)
                .saturating_mul(100);
            let started = std::time::UNIX_EPOCH + std::time::Duration::from_nanos(since);
            Ok(Some((ticks, started)))
        }
    }

    pub(super) fn file_id(path: &Path) -> Option<((u64, u64), u64)> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
        };
        let file = std::fs::File::open(path).ok()?;
        let held = unsafe {
            let mut held: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
            if GetFileInformationByHandle(file.as_raw_handle(), &mut held) == 0 {
                return None;
            }
            held
        };
        let index = (u64::from(held.nFileIndexHigh) << 32) | u64::from(held.nFileIndexLow);
        let file = (u64::from(held.dwVolumeSerialNumber), index);
        Some((file, u64::from(held.nNumberOfLinks)))
    }

    pub(super) fn image(pid: u32) -> Result<Option<PathBuf>, u32> {
        let Some(process) = look_at(pid)? else {
            return Ok(None);
        };
        unsafe {
            let mut buffer = vec![0u16; 32_768];
            let mut size = buffer.len() as u32;
            if QueryFullProcessImageNameW(
                process.0,
                PROCESS_NAME_WIN32,
                buffer.as_mut_ptr(),
                &mut size,
            ) == 0
            {
                return Err(GetLastError());
            }
            buffer.truncate(size as usize);
            Ok(Some(PathBuf::from(String::from_utf16_lossy(&buffer))))
        }
    }
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8], private: bool) -> std::io::Result<()> {
    use std::io::Write;
    let mut random = [0u8; 8];
    getrandom::fill(&mut random).expect("the operating system provides random bytes");
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let temporary = path.with_file_name(format!(
        ".{name}.{}.meta-harness-tmp",
        crate::util::hex(&random)
    ));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, if private { 0o600 } else { 0o666 });
    let result = options
        .open(&temporary)
        .and_then(|mut file| {
            #[cfg(windows)]
            if private {
                owner_only(&temporary, false).map_err(std::io::Error::other)?;
            }
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&temporary, path))
        .and_then(|()| sync_folder(path));
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

pub(crate) fn sync_folder(file: &Path) -> std::io::Result<()> {
    sync_dir(
        file.parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )
}

#[cfg(unix)]
pub(crate) fn sync_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::File::open(dir)?.sync_all()
}

#[cfg(not(unix))]
pub(crate) fn sync_dir(_dir: &Path) -> std::io::Result<()> {
    Ok(())
}
