use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::process::Command;

use super::server::QUIET_ENV;
use crate::asked::{answered, asked, start};
use crate::util::TIMEOUT;

const FIRST_RUN: Duration = Duration::from_secs(60);
const MIGRATION: Duration = Duration::from_secs(240);
const OUTPUT: u64 = 16 * 1024 * 1024;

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
    let ran = asked(probe, "T3 could not name its version", "", FIRST_RUN, 256).await?;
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
    let what = "T3 could not open its database";
    let child = start(command, what)?;
    if let Some(pid) = child.id() {
        super::left_behind::note_started(home, pid)?;
    }
    let answer = answered(child, what, "", MIGRATION, OUTPUT).await?;
    Ok(answer.said().map(drop)?)
}

fn command(binary: &Path, home: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(binary);
    command.args(args).env("T3CODE_HOME", home).envs(QUIET_ENV);
    command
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
        self.run_with_input(what, args, "", &[]).await
    }

    async fn run_with_input(
        &self,
        what: &str,
        args: &[&str],
        input: &str,
        env: &[(&str, &str)],
    ) -> Result<String, String> {
        let mut command = command(self.binary.path()?, &self.home, args);
        command.envs(env.iter().copied());
        let what = format!("T3 could not {what}");
        let answer = asked(command, &what, input, TIMEOUT, OUTPUT).await?;
        Ok(answer.said()?)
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

    pub(crate) async fn pairing_codes(&self) -> Result<Vec<PairingCode>, String> {
        self.list("pairing codes", &["auth", "pairing", "list", "--json"])
            .await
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
        let outcome = self.run_with_input(
            "link the environment",
            &["environment", "link", "--from", "-", "--access", access],
            &format!("{url} {code}\n"),
            &[("T3CODE_ENVIRONMENT_LABEL", label)],
        )
        .await.map_err(|_| "T3 could not link the environment. Check the address and request a new invitation.")?;
        if outcome.contains(": already linked as ") {
            return Err("T3 kept an existing link. Remove it before linking again.".to_owned());
        }
        Ok(())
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
