use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Thread;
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
        has_running_subprocess: bool,
    },
}

impl TerminalEvent {
    fn from_t3(value: &Value) -> Option<Self> {
        Some(match value["type"].as_str()? {
            "snapshot" | "restarted" => snapshot(&value["snapshot"]),
            "output" => Self::Output {
                data: value["data"].as_str()?.to_owned(),
            },
            "exited" => Self::Exited {
                exit_code: value["exitCode"].as_i64(),
            },
            "closed" => Self::Closed,
            "error" => Self::Error {
                message: value["message"].as_str()?.to_owned(),
            },
            "cleared" => Self::Cleared,
            "activity" => Self::Activity {
                cols: cell(&value["cols"]),
                rows: cell(&value["rows"]),
                has_running_subprocess: value["hasRunningSubprocess"].as_bool().unwrap_or(false),
            },
            _ => return None,
        })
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
                    if let Some(event) = TerminalEvent::from_t3(&value) {
                        return Ok(Some(event));
                    }
                }
                None => {
                    return match self.0.failure() {
                        Some(Failure::Refused(error)) => Err(error),
                        _ => Ok(None),
                    };
                }
            }
        }
    }
}

impl Thread {
    fn terminal_launch(&self, terminal: &str, cols: u16, rows: u16) -> Value {
        let worktree = self
            .worktree()
            .map(|path| path.to_string_lossy().into_owned());
        let mut env = json!({"T3CODE_PROJECT_ROOT": self.root});
        if let Some(path) = &worktree {
            env["T3CODE_WORKTREE_PATH"] = json!(path);
        }
        json!({
            "threadId": self.id,
            "terminalId": terminal,
            "cwd": self.folder(),
            "worktreePath": worktree,
            "env": env,
            "cols": cols,
            "rows": rows,
        })
    }

    pub async fn terminal_open(&self, terminal: &str, cols: u16, rows: u16) -> Result<(), String> {
        self.client
            .call("terminal.open", self.terminal_launch(terminal, cols, rows))
            .await
            .map(|_| ())
    }

    pub async fn terminal_events(
        &self,
        terminal: &str,
        cols: u16,
        rows: u16,
    ) -> Result<TerminalEvents, String> {
        let mut input = self.terminal_launch(terminal, cols, rows);
        input["maxHistoryBytes"] = json!(HISTORY_BYTES);
        input["supportsSnapshotSequenceState"] = json!(true);
        Ok(TerminalEvents(
            self.client.stream("terminal.attach", input).await?,
        ))
    }

    pub async fn terminal_write(&self, terminal: &str, data: &str) -> Result<(), String> {
        self.client
            .call(
                "terminal.write",
                json!({"threadId": self.id, "terminalId": terminal, "data": data}),
            )
            .await
            .map(|_| ())
    }

    pub async fn terminal_resize(
        &self,
        terminal: &str,
        cols: u16,
        rows: u16,
    ) -> Result<(), String> {
        self.client
            .call(
                "terminal.resize",
                json!({"threadId": self.id, "terminalId": terminal, "cols": cols, "rows": rows}),
            )
            .await
            .map(|_| ())
    }

    pub async fn terminal_clear(&self, terminal: &str) -> Result<(), String> {
        self.client
            .call(
                "terminal.clear",
                json!({"threadId": self.id, "terminalId": terminal}),
            )
            .await
            .map(|_| ())
    }

    pub async fn terminal_close(&self, terminal: &str) -> Result<(), String> {
        self.client
            .call(
                "terminal.close",
                json!({"threadId": self.id, "terminalId": terminal, "deleteHistory": true}),
            )
            .await
            .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::TerminalEvent;

    #[test]
    fn t3s_terminal_messages_map_to_the_events_the_host_reports() {
        let parse = |value| TerminalEvent::from_t3(&value);
        assert_eq!(
            parse(json!({"type": "output", "data": "hi"})),
            Some(TerminalEvent::Output {
                data: "hi".to_owned()
            })
        );
        assert_eq!(
            parse(json!({"type": "exited", "exitCode": 3})),
            Some(TerminalEvent::Exited { exit_code: Some(3) })
        );
        assert_eq!(
            parse(json!({"type": "closed"})),
            Some(TerminalEvent::Closed)
        );
        assert_eq!(
            parse(json!({"type": "cleared"})),
            Some(TerminalEvent::Cleared)
        );
        assert_eq!(
            parse(json!({"type": "error", "message": "no shell"})),
            Some(TerminalEvent::Error {
                message: "no shell".to_owned()
            })
        );
        assert_eq!(
            parse(
                json!({"type": "activity", "cols": 100, "rows": 30, "hasRunningSubprocess": true})
            ),
            Some(TerminalEvent::Activity {
                cols: Some(100),
                rows: Some(30),
                has_running_subprocess: true,
            })
        );
        assert_eq!(
            parse(
                json!({"type": "snapshot", "snapshot": {"status": "running", "history": "$ ", "historySequenceState": 2, "cols": 80, "rows": 24}})
            ),
            Some(TerminalEvent::Snapshot {
                status: "running".to_owned(),
                history: "$ ".to_owned(),
                history_sequence_state: Some(2),
                cols: Some(80),
                rows: Some(24),
            })
        );
        assert_eq!(parse(json!({"type": "output"})), None);
        assert_eq!(parse(json!({"type": "unknown"})), None);
    }
}
