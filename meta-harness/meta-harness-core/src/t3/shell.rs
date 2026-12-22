use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::task::AbortHandle;

use super::client::{Client, FIRST_WAIT, Pause, Subscription};
use crate::util::lock;

pub(crate) const SHELL: &str = "orchestration.subscribeShell";
const READS: [&str; 4] = ["get", "list", "read", "search"];

#[derive(Default)]
pub(super) struct Shell {
    kept: tokio::sync::Mutex<Option<Kept>>,
    writes: Arc<AtomicU64>,
    told: watch::Sender<()>,
}

struct Kept {
    stream: String,
    writes: u64,
    latest: Arc<Mutex<Arc<Value>>>,
    task: AbortHandle,
}

impl Drop for Kept {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub(super) struct Write(Arc<AtomicU64>);

impl Write {
    pub(super) fn done(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

impl Drop for Write {
    fn drop(&mut self) {
        self.done();
    }
}

impl Shell {
    pub(super) fn write(&self) -> Write {
        Write(self.writes.clone())
    }

    pub(super) fn writes(&self, tag: &str) -> Option<Write> {
        let method = tag.rsplit('.').next().unwrap_or(tag);
        let reads = READS.iter().any(|verb| method.starts_with(verb));
        (!reads).then(|| self.write())
    }
}

impl Client {
    pub(crate) async fn shell(&self) -> Result<Arc<Value>, String> {
        let mut kept = self.shell.kept.lock().await;
        let writes = self.shell.writes.load(Ordering::SeqCst);
        if let Some(kept) = &*kept
            && kept.writes == writes
            && self.streams(&kept.stream)
        {
            return Ok(lock(&kept.latest).clone());
        }
        let opened = self.keep_shell(writes).await?;
        let latest = lock(&opened.latest).clone();
        if kept.replace(opened).is_some() {
            self.shell.told.send_replace(());
        }
        Ok(latest)
    }

    pub(crate) async fn follow_shell(&self, mut changed: impl FnMut(&Value)) {
        let (mut told, mut pause) = (self.shell.told.subscribe(), Pause::default());
        loop {
            match self.shell().await {
                Ok(shell) => changed(&shell),
                Err(_) if self.closed() => return,
                Err(_) => {
                    pause.wait().await;
                    continue;
                }
            }
            pause = Pause::default();
            if told.changed().await.is_err() {
                return;
            }
        }
    }

    async fn keep_shell(&self, writes: u64) -> Result<Kept, String> {
        let mut stream = self.once(SHELL, json!({}))?;
        let first = tokio::time::timeout(FIRST_WAIT, whole(&mut stream)).await;
        let first = first.ok().flatten().ok_or("T3 sent no threads")?;
        let latest = Arc::new(Mutex::new(Arc::new(first)));
        let (id, shown) = (stream.id().to_owned(), latest.clone());
        let told = self.shell.told.clone();
        let task = tokio::spawn(async move {
            while let Some(item) = stream.recv().await {
                take_in(&mut lock(&shown), item);
                told.send_replace(());
            }
            told.send_replace(());
        });
        Ok(Kept {
            stream: id,
            writes,
            latest,
            task: task.abort_handle(),
        })
    }
}

async fn whole(stream: &mut Subscription) -> Option<Value> {
    loop {
        let item = stream.recv().await?;
        if item["snapshot"].is_object() {
            return Some(item);
        }
    }
}

fn take_in(kept: &mut Arc<Value>, mut item: Value) {
    if item["snapshot"].is_object() && item["resolvedRepositoryIdentityRoots"].is_null() {
        *kept = Arc::new(item);
        return;
    }
    let shell = &mut Arc::make_mut(kept)["snapshot"];
    let active = item["location"] != "archive";
    if let Some(projects) = item["snapshot"]["projects"].as_array_mut() {
        for project in projects {
            put(&mut shell["projects"], project.take());
        }
    } else if item["project"].is_object() {
        put(&mut shell["projects"], item["project"].take());
    } else if item["thread"].is_object() {
        if active {
            put(&mut shell["threads"], item["thread"].take());
        } else {
            drop_from(&mut shell["threads"], &item["thread"]["id"]);
        }
    } else if item["projectId"].is_string() {
        drop_from(&mut shell["projects"], &item["projectId"]);
    } else if active && item["threadId"].is_string() {
        drop_from(&mut shell["threads"], &item["threadId"]);
    }
}

fn put(list: &mut Value, record: Value) {
    if let Some(list) = list.as_array_mut() {
        match list.iter_mut().find(|known| known["id"] == record["id"]) {
            Some(known) => *known = record,
            None => list.push(record),
        }
    }
}

fn drop_from(list: &mut Value, id: &Value) {
    if let Some(list) = list.as_array_mut() {
        list.retain(|known| known["id"] != *id);
    }
}
