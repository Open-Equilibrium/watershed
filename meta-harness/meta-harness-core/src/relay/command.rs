use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncWriteExt as _, BufReader};
use tokio::sync::mpsc;

use super::{Ending, Lines, Link, Said};
use crate::platform::Running;

const LEAVES: Duration = Duration::from_secs(1);

pub(super) struct Child {
    child: tokio::process::Child,
    running: Running,
    writer: tokio::task::JoinHandle<()>,
}

pub(super) fn start(
    program: &str,
    args: &[String],
    env: Vec<(String, String)>,
    quiet: bool,
) -> Result<Link, String> {
    let mut command = tokio::process::Command::new(crate::platform::program(program));
    command
        .args(args)
        .envs(env)
        .env_remove(super::GIVEN)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(if quiet {
            Stdio::null()
        } else {
            Stdio::inherit()
        })
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    let mut child = crate::spawn(&mut command)
        .map_err(|error| format!("Could not start {program}: {error}"))?;
    let running = Running::of(&child);
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(format!("Could not talk to {program}."));
    };
    let (to, mut messages) = mpsc::unbounded_channel::<Value>();
    let writer = tokio::spawn(async move {
        while let Some(message) = messages.recv().await {
            if stdin
                .write_all(format!("{message}\n").as_bytes())
                .await
                .is_err()
            {
                break;
            }
        }
    });
    let (heard, from) = mpsc::channel(64);
    tokio::spawn(async move {
        let mut lines = Lines::of(BufReader::new(stdout));
        while let Ok(Some(line)) = lines.next().await {
            for message in super::url::each_message(&line) {
                if heard.send(Said::Message(message)).await.is_err() {
                    return;
                }
            }
        }
    });
    let end = Ending::Command(Box::new(Child {
        child,
        running,
        writer,
    }));
    Ok(Link { to, from, end })
}

impl Child {
    pub(super) async fn end(mut self, now: bool) {
        if tokio::time::timeout(LEAVES, &mut self.writer)
            .await
            .is_err()
        {
            self.writer.abort();
        }
        for hurry in [now, true] {
            if hurry && let Some(pid) = self.running.pid {
                crate::platform::terminate(pid);
            }
            if tokio::time::timeout(LEAVES, self.child.wait())
                .await
                .is_ok()
            {
                break;
            }
        }
        if self.child.try_wait().is_ok_and(|left| left.is_some())
            && let Some(pid) = self.running.pid.take()
        {
            crate::platform::kill_rest(pid);
        }
    }
}
