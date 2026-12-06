use crate::{AppError, AppErrorKind};
use std::{path::Path, process::Command};

pub const SEATBELT_PROFILE: &str = "(version 1)\n(deny default)\n(allow process-exec (literal (param \"WORKER\")))\n(allow sysctl-read)\n(allow file-read* (literal \"/\") (literal (param \"WORKER\")) (subpath \"/System\") (subpath \"/usr/lib\"))\n(allow file-map-executable (subpath \"/System\") (subpath \"/usr/lib\"))\n";

const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confinement {
    Seatbelt,
    #[cfg(any(test, feature = "unconfined-for-tests"))]
    UnconfinedForTests,
}

impl Confinement {
    pub fn token(self) -> &'static str {
        match self {
            Self::Seatbelt => "seatbelt",
            #[cfg(any(test, feature = "unconfined-for-tests"))]
            Self::UnconfinedForTests => "unconfined-for-tests",
        }
    }

    pub fn from_token(token: &str) -> Option<Self> {
        match token {
            "seatbelt" => Some(Self::Seatbelt),
            #[cfg(any(test, feature = "unconfined-for-tests"))]
            "unconfined-for-tests" => Some(Self::UnconfinedForTests),
            _ => None,
        }
    }
}

pub(crate) fn command(program: &Path, confinement: Confinement) -> Result<Command, AppError> {
    let mut command = match confinement {
        #[cfg(any(test, feature = "unconfined-for-tests"))]
        Confinement::UnconfinedForTests => Command::new(program),
        Confinement::Seatbelt => {
            check_launcher()?;
            let mut command = Command::new(SANDBOX_EXEC);
            command
                .args(["-p", SEATBELT_PROFILE, "-D"])
                .arg(format!("WORKER={}", program.display()))
                .arg(program);
            command
        }
    };
    command.arg("--confinement").arg(confinement.token());
    Ok(command)
}

#[cfg(target_os = "macos")]
fn check_launcher() -> Result<(), AppError> {
    use std::os::unix::fs::MetadataExt;
    let metadata = std::fs::symlink_metadata(SANDBOX_EXEC).map_err(|error| {
        AppError::new(
            AppErrorKind::Worker,
            format!("the Seatbelt launcher is unavailable: {error}"),
        )
    })?;
    if !metadata.is_file() || metadata.uid() != 0 || metadata.mode() & 0o022 != 0 {
        return Err(AppError::new(
            AppErrorKind::Worker,
            "the Seatbelt launcher must be a root-owned file that others cannot write",
        ));
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn check_launcher() -> Result<(), AppError> {
    Err(AppError::new(
        AppErrorKind::Worker,
        "Seatbelt confinement exists only on macOS",
    ))
}
