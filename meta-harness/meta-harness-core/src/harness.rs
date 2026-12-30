pub mod fake_t3;
#[cfg(unix)]
pub mod stage;
pub mod there;

use std::time::Duration;

use serde_json::{Value, json};

pub const SUBSCRIBE: &str = "orchestration.subscribeThread";
pub const RECORDS: &str = "orchestration.getThreadProjection";
pub const WAIT: Duration = Duration::from_secs(10);

pub async fn within<T>(what: &str, future: impl Future<Output = T>) -> T {
    tokio::time::timeout(WAIT, future)
        .await
        .unwrap_or_else(|_| panic!("timed out waiting for {what}"))
}

pub async fn until(what: String, done: impl Fn() -> bool) {
    within(&what, async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
}

pub fn projection(records: Value) -> Value {
    let mut projection = json!({
        "thread": {
            "id": "thread-1",
            "title": "Build it",
            "branch": "main",
            "worktreePath": null,
            "runtimeMode": "full-access",
            "modelSelection": {"instanceId": "scripted", "model": "scripted", "options": []},
        },
        "runs": [], "attempts": [], "providerThreads": [], "providerTurns": [],
        "runtimeRequests": [], "messages": [], "turnItems": [], "checkpoints": [],
    });
    for (key, value) in records.as_object().into_iter().flatten() {
        projection[key] = value.clone();
    }
    projection
}

pub fn event(sequence: u64, kind: &str, payload: Value) -> Value {
    json!({"kind": "event", "sequence": sequence, "event": {"type": kind, "payload": payload}})
}

pub fn run(id: &str, ordinal: u64, status: &str, message: &str) -> Value {
    json!({
        "id": id, "ordinal": ordinal, "status": status, "userMessageId": message,
        "startedAt": "2026-11-15T10:00:00.000Z", "completedAt": null,
    })
}

#[cfg(feature = "test-harness")]
pub mod mutation {
    use std::sync::Mutex;
    use std::time::Duration;

    use serde_json::Value;
    use tokio::sync::oneshot::{self, Receiver, Sender, error::TryRecvError};

    use crate::t3::{Client, LOST_CALL};

    static LOST: Mutex<Vec<(String, Loss)>> = Mutex::new(Vec::new());
    const FAILED: &str = "T3 failed.";

    pub enum Loss {
        Call,
        Answer,
        CallFailure,
        AnswerFailure(Receiver<()>),
        AnswerHeld(Receiver<()>),
        AnswerAfter(&'static str, Value),
        CallAfter(&'static str, Value),
        Pause(Sender<()>, Receiver<()>),
    }

    pub fn lose(about: &str, loss: Loss) {
        crate::util::lock(&LOST).push((about.into(), loss));
    }

    pub fn hold(about: &str) -> (Receiver<()>, Sender<()>) {
        let (sent, dispatched) = oneshot::channel();
        let (release, resume) = oneshot::channel();
        lose(about, Loss::Pause(sent, resume));
        (dispatched, release)
    }

    fn taken(about: &str) -> Option<Loss> {
        let mut lost = crate::util::lock(&LOST);
        let at = lost.iter().position(|(known, _)| known == about)?;
        Some(lost.swap_remove(at).1)
    }

    pub(crate) fn pause(about: &str) {
        if let Some(Loss::Pause(sent, mut resume)) = taken(about) {
            let _ = sent.send(());
            while resume.try_recv() == Err(TryRecvError::Empty) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    pub(crate) fn lost(tag: &str, payload: &Value) -> Option<Loss> {
        let about = match tag {
            "scheduledTasks.upsert" => "id",
            "threads.moveWorkspace" => "threadId",
            "orchestration.dispatchCommand" if payload["type"] == "thread.delete" => "threadId",
            _ => return None,
        };
        taken(payload[about].as_str()?)
    }

    pub(crate) async fn deliver(
        client: &Client,
        loss: Loss,
        tag: &str,
        payload: Value,
    ) -> Result<Value, String> {
        match loss {
            Loss::Call => return Err(LOST_CALL.to_owned()),
            Loss::CallFailure => return Err(FAILED.to_owned()),
            Loss::CallAfter(first, other) => {
                client.call(first, other).await?;
                tokio::time::sleep(Duration::from_millis(5)).await;
                return client.deliver(tag, payload).await;
            }
            _ => {}
        }
        let answer = client.deliver(tag, payload);
        match loss {
            Loss::Pause(sent, resume) => {
                let paused = async {
                    let _ = sent.send(());
                    let _ = resume.await;
                };
                return tokio::join!(answer, paused).0;
            }
            Loss::AnswerFailure(until) => {
                let _ = (answer.await, until.await);
                Err(FAILED.to_owned())
            }
            Loss::AnswerAfter(next, other) => {
                let answer = answer.await;
                client.call(next, other).await?;
                answer
            }
            Loss::AnswerHeld(until) => (answer.await, until.await).0,
            _ => {
                let _ = answer.await;
                Err(LOST_CALL.to_owned())
            }
        }
    }
}
