use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

mod reference;

pub use liquid_app_runtime::{MAX_FONT_BYTES, MAX_PICTURE_BYTES, is_asset, is_font};
pub use reference::*;

pub const MAX_REQUEST_BYTES: usize = 256 * 1024;
pub const MAX_IMPORT_FILES: usize = 10_000;
pub const MAX_IMPORT_PAGES: usize = 20_000;
pub const MAX_IMPORT_PATH: usize = 4_096;
pub const MAX_IMPORT_TEXT: u64 = 64 << 20;
pub const MAX_IMPORT_IMAGE: u64 = 256 << 20;
pub const MAX_IMPORT_IMAGES: u64 = 1 << 30;
pub const MAX_TABLE_FILE_BYTES: usize = 50 << 20;
pub const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_CLIENTS: usize = 4;
pub const CLIENT_WAIT: Duration = Duration::from_secs(10);
pub const LONGEST_ANSWER: Duration = Duration::from_secs(10 * 60);
pub const RENDER_WAIT: Duration = Duration::from_secs(60);
pub const MAX_RENDER_STEPS: usize = 50;
pub const MAX_RENDER_FILES: usize = 20;
pub const MAX_RENDER_FILE_BYTES: u64 = 10 << 20;
pub const MAX_REMEMBERED_THREADS: usize = 10_000;
pub const PAGES_DEFAULT: usize = 50;
pub const PAGES_MAX: usize = 500;
pub const MAX_SEARCHED_HITS: usize = 10_000;
pub const HITS_PER_ROUND: usize = 200;
pub const ROWS_DEFAULT: usize = 50;
pub const ROWS_MAX: usize = 200;
pub const MAX_ROWS_PER_CHANGE: usize = 200;
pub const MAX_CHANGE_BYTES: usize = 1 << 20;
pub const COMMENTS_DEFAULT: usize = 50;
pub const COMMENTS_MAX: usize = 200;
pub const MAX_ROUTINE_REQUESTS: usize = 10;
pub const MAX_ROUTINE_TITLE: usize = 200;
pub const MAX_ROUTINE_PROMPT: usize = 20_000;
pub const LINKS_DEFAULT: usize = 50;
pub const LINKS_MAX: usize = 200;
pub const HISTORY_DEFAULT: usize = 20;
pub const HISTORY_MAX: usize = 200;

const SUPPORT_DIR: &str = if cfg!(target_os = "linux") {
    ".local/share/liquid"
} else {
    "Library/Application Support/Liquid"
};

pub fn socket_path_in(home: &Path) -> PathBuf {
    home.join(SUPPORT_DIR).join("cli/channel.sock")
}

pub fn liq_link_in(home: &Path) -> PathBuf {
    home.join(SUPPORT_DIR).join("bin/liq")
}

pub fn liq_link() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
    Ok(liq_link_in(Path::new(&home)))
}

#[cfg(unix)]
pub fn point_liq_link(link: &Path, bundled: &Path) -> Result<(), String> {
    if std::fs::read_link(link).is_ok_and(|target| target == bundled) {
        return Ok(());
    }
    let folder = link.parent().ok_or("the liq link has no folder")?;
    std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    let temp = folder.join(format!(".liq-{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&temp);
    std::os::unix::fs::symlink(bundled, &temp).map_err(|error| error.to_string())?;
    std::fs::rename(&temp, link).map_err(|error| {
        let _ = std::fs::remove_file(&temp);
        error.to_string()
    })
}

pub fn off_path(socket: &Path) -> PathBuf {
    socket.with_file_name("channel-off")
}

pub fn socket_path() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
    #[cfg(target_os = "linux")]
    if let Some(socket) = runtime_socket(Path::new(&home), std::env::var_os("XDG_RUNTIME_DIR")) {
        return Ok(socket);
    }
    Ok(socket_path_in(Path::new(&home)))
}

#[cfg(target_os = "linux")]
fn runtime_socket(home: &Path, runtime: Option<std::ffi::OsString>) -> Option<PathBuf> {
    use std::os::unix::fs::MetadataExt;

    let owner = std::fs::metadata(home).ok()?.uid();
    let runtime = runtime.map_or_else(|| format!("/run/user/{owner}").into(), PathBuf::from);
    let found = std::fs::symlink_metadata(&runtime).ok()?;
    (runtime.is_absolute() && found.is_dir() && found.uid() == owner && found.mode() & 0o022 == 0)
        .then(|| runtime.join("liquid/channel.sock"))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub thread: String,
    pub command: String,
    #[serde(default)]
    pub args: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waits: Option<Waits>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Waits {
    Grant,
    Proposal,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Failure {
    pub code: String,
    pub error: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub again: Option<u64>,
}

impl Failure {
    pub fn new(code: &str, error: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            error: error.into(),
            limit: None,
            command: None,
            again: None,
        }
    }

    pub fn limit(
        code: &str,
        error: impl Into<String>,
        limit: usize,
        command: Option<&str>,
    ) -> Self {
        Self {
            limit: u64::try_from(limit).ok(),
            command: command.map(Into::into),
            ..Self::new(code, error)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Response {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<Failure>,
}

impl From<Result<Value, Failure>> for Response {
    fn from(outcome: Result<Value, Failure>) -> Self {
        let (result, error) = match outcome {
            Ok(value) => (Some(value), None),
            Err(error) => (None, Some(error)),
        };
        Self {
            ok: error.is_none(),
            result,
            error,
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn the_socket_lives_only_in_a_runtime_folder_of_the_same_account() {
        let home = std::env::temp_dir().join(format!("liquid-runtime-{}", std::process::id()));
        let own = home.join("run");
        std::fs::create_dir_all(&own).unwrap();
        let link = home.join("link");
        std::os::unix::fs::symlink(&own, &link).unwrap();
        let socket = |runtime: &Path| runtime_socket(&home, Some(runtime.into()));
        assert_eq!(socket(&own), Some(own.join("liquid/channel.sock")));
        for refused in ["", "run", "/proc", "/none"] {
            assert_eq!(socket(Path::new(refused)), None, "{refused}");
        }
        assert_eq!(socket(&link), None);
        std::fs::set_permissions(&own, std::fs::Permissions::from_mode(0o777)).unwrap();
        assert_eq!(socket(&own), None);
        std::fs::remove_dir_all(&home).unwrap();
    }
}
