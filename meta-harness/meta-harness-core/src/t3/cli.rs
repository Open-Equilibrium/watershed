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

#[derive(Clone)]
pub(crate) struct Verified {
    path: PathBuf,
    file: (u64, u64),
}

impl Verified {
    pub(super) fn path(&self) -> Result<&Path, String> {
        if crate::platform::file_identity(&self.path) != Some(self.file) {
            return Err(format!(
                "The T3 executable at {} changed.",
                self.path.display()
            ));
        }
        Ok(&self.path)
    }

    #[cfg(test)]
    pub(crate) fn absent() -> Self {
        Self {
            path: PathBuf::new(),
            file: (0, 0),
        }
    }

    pub(crate) async fn recheck(&self) -> Result<(), String> {
        check_version(self.path()?).await?;
        self.path().map(drop)
    }
}

pub(crate) async fn verified(binary: &Path) -> Result<Verified, String> {
    let path = binary
        .canonicalize()
        .map_err(|e| format!("Could not locate T3: {e}"))?;
    let file = crate::platform::file_identity(&path)
        .ok_or_else(|| format!("Could not identify T3 at {}.", path.display()))?;
    let binary = Verified { path, file };
    binary.recheck().await?;
    Ok(binary)
}

async fn check_version(binary: &Path) -> Result<(), String> {
    let home = std::env::temp_dir().join(super::fresh_id("t3-version"));
    let probe = command(binary, &home, &["--version"]);
    let ran = crate::config::Checker::from_env()
        .finish(probe, "T3 --version", "", 256)
        .await?;
    let version = super::t3_version();
    let expected = format!("t3 v{version}");
    if !ran.success || !ran.stdout.lines().eq([expected.as_str()]) {
        return Err(format!(
            "Could not verify {} as T3 {version}.",
            binary.display()
        ));
    }
    Ok(())
}

pub(crate) async fn migrate(binary: &Verified, home: &Path) -> Result<(), String> {
    let _ = std::fs::remove_file(super::runtime_file(home));
    let args = ["auth", "session", "list", "--json"];
    let mut command = command(binary.path()?, home, &args);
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

pub(crate) const LINK_PAIRING_LABEL: &str = "meta-harness";

#[derive(serde::Deserialize)]
pub(crate) struct PairingCode {
    pub(crate) id: String,
    pub(crate) label: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Linked {
    pub(crate) environment_id: String,
    pub(crate) status: String,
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

#[derive(Clone)]
pub(crate) struct Cli {
    binary: Verified,
    home: PathBuf,
}

impl Cli {
    pub(crate) fn new(binary: Verified, home: PathBuf) -> Self {
        Self { binary, home }
    }

    async fn run(&self, what: &str, args: &[&str]) -> Result<String, String> {
        self.run_with_input(what, args, None, &[]).await
    }

    async fn run_with_input(
        &self,
        what: &str,
        args: &[&str],
        input: Option<&str>,
        env: &[(&str, &str)],
    ) -> Result<String, String> {
        let mut command = command(self.binary.path()?, &self.home, args);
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

    async fn list<T: serde::de::DeserializeOwned>(
        &self,
        what: &str,
        args: &[&str],
    ) -> Result<Vec<T>, String> {
        let text = self.run(&format!("list the {what}"), args).await?;
        serde_json::from_str(&text).map_err(|e| format!("T3 listed its {what} unexpectedly: {e}"))
    }

    pub(super) async fn issue(&self) -> Result<String, String> {
        self.run(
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

    pub(crate) async fn pairing_code(&self, access: Access) -> Result<String, String> {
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
        let text = self.run("issue a pairing code", &args).await?;
        serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|value| value["credential"].as_str().map(str::to_owned))
            .ok_or_else(|| "T3 issued no pairing code.".to_owned())
    }

    pub(crate) async fn pairing_codes(&self) -> Result<Vec<PairingCode>, String> {
        self.list("pairing codes", &["auth", "pairing", "list", "--json"])
            .await
    }

    pub(crate) async fn revoke_pairing_code(&self, id: &str) -> Result<(), String> {
        self.run("revoke a pairing code", &["auth", "pairing", "revoke", id])
            .await
            .map(drop)
    }

    pub(crate) async fn links(&self) -> Result<Vec<Linked>, String> {
        self.list("linked environments", &["environment", "list", "--json"])
            .await
    }

    pub(crate) async fn link(
        &self,
        url: &str,
        code: &str,
        access: &str,
        label: &str,
    ) -> Result<(), String> {
        self.run_with_input(
            "link the environment",
            &["environment", "link", "--from", "-", "--access", access],
            Some(&format!("{url} {code}\n")),
            &[("T3CODE_ENVIRONMENT_LABEL", label)],
        )
        .await
        .map(drop)
    }

    pub(crate) async fn unlink(&self, environment_id: &str) -> Result<(), String> {
        self.run(
            "unlink the environment",
            &["environment", "unlink", environment_id],
        )
        .await
        .map(drop)
    }

    pub(crate) async fn sessions(&self) -> Result<Vec<Session>, String> {
        self.list("sessions", &["auth", "session", "list", "--json"])
            .await
    }

    pub(crate) async fn end_session(&self, id: &str) -> Result<(), String> {
        self.run("end a session", &["auth", "session", "revoke", id])
            .await
            .map(drop)
    }
}
