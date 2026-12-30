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

pub mod removal {
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, mpsc};
    use tokio::sync::oneshot;

    struct Pause {
        folder: PathBuf,
        ready: oneshot::Sender<()>,
        resume: mpsc::Receiver<()>,
        done: oneshot::Sender<()>,
    }

    static PAUSES: Mutex<Vec<Pause>> = Mutex::new(Vec::new());

    pub fn pause(
        folder: PathBuf,
    ) -> (
        oneshot::Receiver<()>,
        mpsc::Sender<()>,
        oneshot::Receiver<()>,
    ) {
        let (ready, waiting) = oneshot::channel();
        let (release, resume) = mpsc::channel();
        let (done, ended) = oneshot::channel();
        crate::util::lock(&PAUSES).push(Pause {
            folder,
            ready,
            resume,
            done,
        });
        (waiting, release, ended)
    }

    pub(crate) fn before(folder: &Path) -> Option<oneshot::Sender<()>> {
        let pause = {
            let mut pauses = crate::util::lock(&PAUSES);
            let at = pauses.iter().position(|p| p.folder == folder)?;
            pauses.swap_remove(at)
        };
        let _ = pause.ready.send(());
        let _ = pause.resume.recv_timeout(super::WAIT * 3);
        Some(pause.done)
    }
}

#[cfg(feature = "test-harness")]
pub mod mutation {
    use std::sync::Mutex;
    use tokio::sync::oneshot::{self, Receiver, Sender};

    pub(crate) struct Hold {
        thread: String,
        sent: Sender<()>,
        resume: Receiver<()>,
    }

    static HOLDS: Mutex<Vec<Hold>> = Mutex::new(Vec::new());
    static LOST: Mutex<Vec<(String, Loss)>> = Mutex::new(Vec::new());

    pub enum Loss {
        Call,
        Answer,
        CallFailure,
        AnswerFailure(Receiver<()>),
        AnswerHeld(Receiver<()>),
        AnswerAfter(&'static str, serde_json::Value),
        CallAfter(&'static str, serde_json::Value),
    }

    pub fn lose(task: &str, loss: Loss) {
        crate::util::lock(&LOST).push((task.into(), loss));
    }

    pub(crate) fn lost(tag: &str, payload: &serde_json::Value) -> Option<Loss> {
        let mut lost = crate::util::lock(&LOST);
        let at = lost
            .iter()
            .position(|(task, _)| tag == "scheduledTasks.upsert" && payload["id"] == **task);
        at.map(|at| lost.swap_remove(at).1)
    }

    pub fn hold(thread: &str) -> (Receiver<()>, Sender<()>) {
        let (sent, dispatched) = oneshot::channel();
        let (release, resume) = oneshot::channel();
        crate::util::lock(&HOLDS).push(Hold {
            thread: thread.into(),
            sent,
            resume,
        });
        (dispatched, release)
    }

    pub(crate) fn take(tag: &str, payload: &serde_json::Value) -> Option<Hold> {
        if tag != "threads.moveWorkspace"
            && !(tag == "orchestration.dispatchCommand" && payload["type"] == "thread.delete")
        {
            return None;
        }
        let mut holds = crate::util::lock(&HOLDS);
        let at = holds.iter().position(|h| payload["threadId"] == h.thread)?;
        Some(holds.swap_remove(at))
    }

    impl Hold {
        pub(crate) async fn dispatched(self) {
            let _ = self.sent.send(());
            let _ = self.resume.await;
        }
    }
}
