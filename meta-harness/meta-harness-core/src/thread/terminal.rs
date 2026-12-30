use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Thread;
use crate::host::TERMINALS;
use crate::t3::answer::{each, text};
use crate::t3::{Failure, Subscription};

const HISTORY_BYTES: u64 = 512 * 1024;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TerminalEvent {
    Snapshot {
        status: String,
        history: String,
        history_sequence_state: Option<u32>,
        cols: Option<u16>,
        rows: Option<u16>,
    },
    Output {
        data: String,
    },
    Exited {
        #[serde(alias = "exitCode")]
        exit_code: Option<i64>,
    },
    Closed,
    Error {
        message: String,
    },
    Cleared,
    Activity {
        cols: Option<u16>,
        rows: Option<u16>,
        #[serde(default, alias = "hasRunningSubprocess")]
        has_running_subprocess: bool,
    },
}

impl TerminalEvent {
    fn from_t3(value: Value) -> Option<Self> {
        match value["type"].as_str()? {
            "snapshot" | "restarted" => Some(snapshot(&value["snapshot"])),
            _ => serde_json::from_value(value).ok(),
        }
    }
}

fn snapshot(value: &Value) -> TerminalEvent {
    TerminalEvent::Snapshot {
        status: value["status"].as_str().unwrap_or_default().to_owned(),
        history: value["history"].as_str().unwrap_or_default().to_owned(),
        history_sequence_state: value["historySequenceState"]
            .as_u64()
            .and_then(|state| u32::try_from(state).ok()),
        cols: cell(&value["cols"]),
        rows: cell(&value["rows"]),
    }
}

fn cell(value: &Value) -> Option<u16> {
    value.as_u64().and_then(|cells| u16::try_from(cells).ok())
}

pub struct TerminalEvents(Subscription);

impl TerminalEvents {
    pub async fn recv(&mut self) -> Result<Option<TerminalEvent>, String> {
        loop {
            match self.0.recv().await {
                Some(value) => {
                    if let Some(event) = TerminalEvent::from_t3(value) {
                        return Ok(Some(event));
                    }
                }
                None => {
                    return match self.0.failure() {
                        Some(Failure::Refused(error, _)) => Err(error),
                        _ => Ok(None),
                    };
                }
            }
        }
    }
}

impl Thread {
    pub async fn terminal_open(&self, terminal: &str, cols: u16, rows: u16) -> Result<(), String> {
        let worktree = self
            .worktree()
            .map(|path| path.to_string_lossy().into_owned());
        let mut env = json!({"T3CODE_PROJECT_ROOT": self.root});
        if let Some(path) = &worktree {
            env["T3CODE_WORKTREE_PATH"] = json!(path);
        }
        let launch = json!({
            "terminalId": terminal,
            "worktreePath": worktree,
            "env": env,
            "cols": cols,
            "rows": rows,
            "threadId": self.id,
        });
        self.in_folder("terminal.open", launch).await.map(drop)
    }

    pub async fn terminal_events(
        &self,
        terminal: &str,
        cols: u16,
        rows: u16,
    ) -> Result<TerminalEvents, String> {
        let input = json!({
            "threadId": self.id,
            "terminalId": terminal,
            "cols": cols,
            "rows": rows,
            "maxHistoryBytes": HISTORY_BYTES,
            "supportsSnapshotSequenceState": true,
        });
        Ok(TerminalEvents(
            self.client.stream("terminal.attach", input).await?,
        ))
    }

    pub async fn terminals(&self) -> Result<Vec<String>, String> {
        let listed = self.client.first(TERMINALS).await?.unwrap_or_default();
        Ok(each(&listed["terminals"])
            .filter(|terminal| terminal["threadId"] == self.id.as_str())
            .filter(|terminal| matches!(terminal["status"].as_str(), Some("running" | "starting")))
            .map(|terminal| text(&terminal["terminalId"]))
            .collect())
    }
}
