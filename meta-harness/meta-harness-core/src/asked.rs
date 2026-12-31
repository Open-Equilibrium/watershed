use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, Command};

pub const TOO_SLOW: &str = "it took longer than";

pub struct Answer {
    what: String,
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Unanswered {
    NotStarted(String),
    TooSlow(String),
    Failed(String),
}

impl From<Unanswered> for String {
    fn from(why: Unanswered) -> Self {
        let (Unanswered::NotStarted(text) | Unanswered::TooSlow(text) | Unanswered::Failed(text)) =
            why;
        text
    }
}

impl Answer {
    pub fn said(self) -> Result<String, Unanswered> {
        if self.success {
            return Ok(self.stdout);
        }
        let reason = self.stderr.trim();
        Err(Unanswered::Failed(format!("{}: {reason}", self.what)))
    }
}

pub async fn asked(
    command: impl Into<Command>,
    what: &str,
    input: &str,
    limit: Duration,
    most: u64,
) -> Result<Answer, Unanswered> {
    let mut command = command.into();
    command.stdin(if input.is_empty() {
        Stdio::null()
    } else {
        Stdio::piped()
    });
    answered(start(command, what)?, what, input, limit, most).await
}

pub(crate) fn start(mut command: Command, what: &str) -> Result<Child, Unanswered> {
    #[cfg(unix)]
    command.process_group(0);
    command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    crate::spawn(&mut command)
        .map_err(|e| Unanswered::NotStarted(format!("{what}: it could not start: {e}")))
}

pub(crate) async fn answered(
    mut child: Child,
    what: &str,
    input: &str,
    limit: Duration,
    most: u64,
) -> Result<Answer, Unanswered> {
    async fn read(stream: Option<impl AsyncRead + Unpin>, most: u64) -> String {
        let mut bytes = Vec::new();
        if let Some(stream) = stream {
            let _ = stream.take(most).read_to_end(&mut bytes).await;
        }
        String::from_utf8_lossy(&bytes).into_owned()
    }
    let mut running = crate::platform::Running::of(&child);
    let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let feed = async move {
        if let Some(mut stdin) = stdin {
            return stdin.write_all(input.as_bytes()).await;
        }
        Ok(())
    };
    let talk = async {
        let (sent, stdout, stderr) = tokio::join!(feed, read(stdout, most), read(stderr, most));
        let ended = child.wait().await;
        (
            sent,
            stdout,
            stderr,
            ended.is_ok_and(|status| status.success()),
        )
    };
    let Ok((sent, stdout, stderr, success)) = tokio::time::timeout(limit, talk).await else {
        let seconds = limit.as_secs_f32();
        return Err(Unanswered::TooSlow(format!(
            "{what}: {TOO_SLOW} {seconds} seconds and was stopped"
        )));
    };
    running.pid = None;
    if success {
        sent.map_err(|error| Unanswered::Failed(format!("{what}: {error}")))?;
    }
    Ok(Answer {
        what: what.to_owned(),
        success,
        stdout,
        stderr,
    })
}
