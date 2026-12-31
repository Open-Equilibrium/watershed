use crate::{AppError, error::worker};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

pub const SEATBELT_PROFILE: &str = r##"(version 1)
(deny default)
(allow process-exec (literal (param "WORKER")))
(allow sysctl-read (sysctl-name "hw.pagesize_compat"))
(allow file-read-data (literal "/") (literal "/dev/fd"))
(allow file-read-data (regex #"^/private/var/db/timezone/tz/[^/]+/zoneinfo/" #"^/usr/share/zoneinfo[.]default/"))
(allow file-read-metadata (literal "/etc") (literal "/var") (literal "/private/etc/localtime") (literal "/private/var/db/timezone/zoneinfo"))
(deny process-info* process-info-codesignature)
(deny syscall-mig (kernel-mig-routine host_get_io_master))
(deny syscall-unix (syscall-number SYS_gethostuuid SYS_getfsstat SYS_getfsstat64 SYS_getlogin))
(deny syscall-unix (syscall-number SYS_getpgid SYS_getsid SYS_getpriority SYS_kqueue SYS_kevent_qos SYS_kevent_id))
"##;

const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confinement {
    Seatbelt,
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    Linux,
    #[cfg(any(test, feature = "unconfined-for-tests"))]
    UnconfinedForTests,
}

impl Confinement {
    pub fn token(self) -> &'static str {
        match self {
            Self::Seatbelt => "seatbelt",
            #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
            Self::Linux => "linux",
            #[cfg(any(test, feature = "unconfined-for-tests"))]
            Self::UnconfinedForTests => "unconfined-for-tests",
        }
    }

    pub fn from_token(token: &str) -> Option<Self> {
        match token {
            "seatbelt" => Some(Self::Seatbelt),
            #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
            "linux" => Some(Self::Linux),
            #[cfg(any(test, feature = "unconfined-for-tests"))]
            "unconfined-for-tests" => Some(Self::UnconfinedForTests),
            _ => None,
        }
    }
}

pub(crate) fn worker_file(program: &Path) -> Result<PathBuf, AppError> {
    program
        .canonicalize()
        .map_err(|error| worker(format!("the App worker is unavailable: {error}")))
}

pub(crate) fn command(program: &Path, confinement: Confinement) -> Result<Command, AppError> {
    let mut command = Command::new(program);
    if confinement == Confinement::Seatbelt {
        check_launcher()?;
        command = Command::new(SANDBOX_EXEC);
        command
            .args(["-p", SEATBELT_PROFILE, "-D"])
            .arg(format!("WORKER={}", program.display()))
            .arg(program);
    }
    command.arg("--confinement").arg(confinement.token());
    Ok(command)
}

#[cfg(target_os = "macos")]
fn check_launcher() -> Result<(), AppError> {
    use std::os::unix::fs::MetadataExt;
    let metadata = std::fs::symlink_metadata(SANDBOX_EXEC)
        .map_err(|error| worker(format!("the Seatbelt launcher is unavailable: {error}")))?;
    if !metadata.is_file() || metadata.uid() != 0 || metadata.mode() & 0o022 != 0 {
        return Err(worker(
            "the Seatbelt launcher must be a root-owned file that others cannot write",
        ));
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn check_launcher() -> Result<(), AppError> {
    Err(worker("Seatbelt confinement exists only on macOS"))
}
