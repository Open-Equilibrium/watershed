mod account;
mod activity;
mod agents;
mod apply;
mod arrival;
mod attachments;
mod capabilities;
mod carry;
mod check;
mod client;
mod command_output;
mod composer;
mod config;
mod details;
mod device_threads;
mod diff;
pub(crate) mod fake_t3;
mod followed;
mod git;
mod github_accounts;
mod handoff;
mod homes;
mod host;
mod host_notices;
mod host_settings;
mod hosts;
mod html_render;
mod instance_homes;
mod instruction_sources;
mod issue;
mod limit_sources;
mod lineage;
mod linked;
mod linked_model;
mod listener;
mod mcp_sign_in;
mod notices;
mod probe;
mod project_gone;
mod projection;
mod provider_instances;
mod provider_setup;
mod pull_request;
mod queue;
#[cfg(unix)]
mod relay;
mod remote;
mod repositories;
mod repository;
mod revert;
mod scheduled_tasks;
mod secrets;
mod setup_retry;
mod shell;
mod statistics;
mod t3_server;
mod thread;
mod thread_list;
mod thread_sets;
mod timeline;
mod timeouts;
mod tool_approvals;
mod tools;
mod usage;
#[cfg(unix)]
mod versions;
mod workflows;

use std::future::Future;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures_util::StreamExt as _;

pub(crate) const WAIT: Duration = Duration::from_secs(10);

pub(super) async fn relayed(
    items: &mut (impl futures_util::Stream<Item = Result<serde_json::Value, String>> + Unpin),
) -> usize {
    let mut count = 0;
    let mut quiet = WAIT;
    while count <= crate::api::PREVIEW_QUEUE
        && let Ok(Some(_)) = tokio::time::timeout(quiet, items.next()).await
    {
        count += 1;
        quiet = Duration::from_millis(300);
    }
    count
}

pub(super) struct Dir(PathBuf);

impl Dir {
    pub(super) fn new() -> Self {
        let mut bytes = [0u8; 8];
        getrandom::fill(&mut bytes).unwrap();
        let name: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let dir = std::env::temp_dir().join(format!("mh-{name}"));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Deref for Dir {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(super) fn put(path: impl AsRef<Path>, text: impl AsRef<[u8]>) {
    let path = path.as_ref();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

pub(super) fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[cfg(unix)]
pub(super) fn ended(pid: &str) -> bool {
    let shown = std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", pid])
        .output();
    let state = String::from_utf8(shown.unwrap().stdout).unwrap();
    state.trim().is_empty() || state.starts_with('Z')
}

#[cfg(unix)]
pub(super) fn executable(path: &Path, script: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, script).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

pub(crate) async fn within<T>(what: &str, future: impl Future<Output = T>) -> T {
    tokio::time::timeout(WAIT, future)
        .await
        .unwrap_or_else(|_| panic!("timed out waiting for {what}"))
}

pub(super) async fn until(what: String, done: impl Fn() -> bool) {
    within(&what, async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
}
