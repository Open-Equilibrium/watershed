use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;
use tokio::process::{Child, Command};

use super::server::QUIET_ENV;
use crate::hosts::Access;
use crate::util::TIMEOUT;

const MIGRATION: Duration = Duration::from_secs(240);

fn scopes(access: Access) -> &'static [&'static str] {
    match access {
        Access::ReadOnly => &["orchestration:read"],
        Access::FullAccess => &[
            "orchestration:read",
            "orchestration:operate",
            "settings:write",
            "source-control:write",
        ],
        Access::ApprovalRequired | Access::AutoAcceptEdits | Access::Auto => {
            &["orchestration:read", "orchestration:operate"]
        }
    }
}

async fn run(binary: &Path, home: &Path, what: &str, args: &[&str]) -> Result<String, String> {
    run_with_input(binary, home, what, args, None, &[]).await
}

pub(crate) async fn migrate(binary: &Path, home: &Path) -> Result<(), String> {
    let _ = std::fs::remove_file(super::runtime_file(home));
    let args = ["auth", "session", "list", "--json"];
    let mut command = command(binary, home, &args);
    command.stdin(super::left_behind::starting(home)?);
    let child = spawn(&mut command)?;
    if let Some(pid) = child.id() {
        super::left_behind::note_started(home, pid)?;
    }
    tokio::time::timeout(MIGRATION, ended(child, "open its database"))
        .await
        .map_err(|_| "T3 could not open its database: it took longer than 4 minutes.".to_owned())?
        .map(drop)
}

async fn run_with_input(
    binary: &Path,
    home: &Path,
    what: &str,
    args: &[&str],
    input: Option<&str>,
    env: &[(&str, &str)],
) -> Result<String, String> {
    let mut command = command(binary, home, args);
    command.envs(env.iter().copied());
    if input.is_some() {
        command.stdin(Stdio::piped());
    }
    let mut child = spawn(&mut command)?;
    let ran = async {
        if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
            use tokio::io::AsyncWriteExt;
            stdin
                .write_all(text.as_bytes())
                .await
                .map_err(|e| format!("Could not give T3 its input: {e}"))?;
        }
        ended(child, what).await
    };
    tokio::time::timeout(TIMEOUT, ran)
        .await
        .map_err(|_| format!("T3 could not {what}: it took longer than 30 seconds."))?
}

fn command(binary: &Path, home: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(binary);
    command
        .args(args)
        .env("T3CODE_HOME", home)
        .envs(QUIET_ENV)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    command
}

fn spawn(command: &mut Command) -> Result<Child, String> {
    crate::spawn(command).map_err(|e| format!("Could not run T3: {e}"))
}

async fn ended(child: Child, what: &str) -> Result<String, String> {
    let output = child
        .wait_with_output()
        .await
        .map_err(|e| format!("Could not run T3: {e}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(format!(
            "T3 could not {what}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

pub(super) async fn issue(binary: PathBuf, home: PathBuf) -> Result<String, String> {
    run(
        &binary,
        &home,
        "issue a session",
        &[
            "auth",
            "session",
            "issue",
            "--label",
            LINK_PAIRING_LABEL,
            "--ttl",
            "24h",
            "--token-only",
        ],
    )
    .await
    .map(|token| token.trim().to_owned())
}

async fn list<T: serde::de::DeserializeOwned>(
    binary: &Path,
    home: &Path,
    what: &str,
    args: &[&str],
) -> Result<Vec<T>, String> {
    let text = run(binary, home, &format!("list the {what}"), args).await?;
    serde_json::from_str(&text).map_err(|e| format!("T3 listed its {what} unexpectedly: {e}"))
}

pub(crate) const LINK_PAIRING_LABEL: &str = "meta-harness";

pub(crate) async fn pairing_code(
    binary: &Path,
    home: &Path,
    access: Access,
) -> Result<String, String> {
    let mut args = vec![
        "auth",
        "pairing",
        "create",
        "--json",
        "--ttl",
        "5m",
        "--label",
        LINK_PAIRING_LABEL,
    ];
    for scope in scopes(access) {
        args.extend(["--scope", scope]);
    }
    let text = run(binary, home, "issue a pairing code", &args).await?;
    serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|value| value["credential"].as_str().map(str::to_owned))
        .ok_or_else(|| "T3 issued no pairing code.".to_owned())
}

#[derive(serde::Deserialize)]
pub(crate) struct PairingCode {
    pub(crate) id: String,
    pub(crate) label: Option<String>,
}

pub(crate) async fn pairing_codes(binary: &Path, home: &Path) -> Result<Vec<PairingCode>, String> {
    list(
        binary,
        home,
        "pairing codes",
        &["auth", "pairing", "list", "--json"],
    )
    .await
}

pub(crate) async fn revoke_pairing_code(
    binary: &Path,
    home: &Path,
    id: &str,
) -> Result<(), String> {
    run(
        binary,
        home,
        "revoke a pairing code",
        &["auth", "pairing", "revoke", id],
    )
    .await
    .map(|_| ())
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Linked {
    pub(crate) environment_id: String,
    pub(crate) status: String,
}

pub(crate) async fn links(binary: &Path, home: &Path) -> Result<Vec<Linked>, String> {
    list(
        binary,
        home,
        "linked environments",
        &["environment", "list", "--json"],
    )
    .await
}

pub(crate) async fn link(
    binary: &Path,
    home: &Path,
    url: &str,
    code: &str,
    access: &str,
    label: &str,
) -> Result<(), String> {
    run_with_input(
        binary,
        home,
        "link the environment",
        &["environment", "link", "--from", "-", "--access", access],
        Some(&format!("{url} {code}\n")),
        &[("T3CODE_ENVIRONMENT_LABEL", label)],
    )
    .await
    .map(|_| ())
}

#[derive(serde::Deserialize)]
pub(crate) struct Session {
    #[serde(rename = "sessionId")]
    pub(crate) id: String,
    pub(crate) subject: String,
    pub(crate) client: SessionClient,
}

#[derive(serde::Deserialize)]
pub(crate) struct SessionClient {
    pub(crate) label: Option<String>,
}

pub(crate) async fn sessions(binary: &Path, home: &Path) -> Result<Vec<Session>, String> {
    list(
        binary,
        home,
        "sessions",
        &["auth", "session", "list", "--json"],
    )
    .await
}

pub(crate) async fn end_session(binary: &Path, home: &Path, id: &str) -> Result<(), String> {
    run(
        binary,
        home,
        "end a session",
        &["auth", "session", "revoke", id],
    )
    .await
    .map(|_| ())
}

pub(crate) async fn unlink(binary: &Path, home: &Path, environment_id: &str) -> Result<(), String> {
    run(
        binary,
        home,
        "unlink the environment",
        &["environment", "unlink", environment_id],
    )
    .await
    .map(|_| ())
}
