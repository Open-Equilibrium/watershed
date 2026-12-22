use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::task::AbortHandle;
use tokio::time::Instant;

use super::client::{Client, FIRST_WAIT, PAUSE_MOST, Pause, Subscription};
use crate::util::lock;

pub(crate) const SHELL: &str = "orchestration.subscribeShell";
const READS: [&str; 4] = ["get", "list", "read", "search"];

#[derive(Default)]
pub(super) struct Shell {
    kept: tokio::sync::Mutex<Option<Kept>>,
    writes: Arc<AtomicU64>,
    told: watch::Sender<News>,
}

#[derive(Clone, Copy, Default, PartialEq)]
struct News {
    version: u64,
    ends: u64,
}

fn tell(told: &watch::Sender<News>) {
    told.send_modify(|news| news.version += 1);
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
        Ok(self.shell_as_told().await?.1)
    }

    async fn shell_as_told(&self) -> Result<(News, Arc<Value>), String> {
        let mut kept = self.shell.kept.lock().await;
        let writes = self.shell.writes.load(Ordering::SeqCst);
        let current = kept
            .as_ref()
            .filter(|kept| kept.writes == writes && self.streams(&kept.stream));
        if current.is_none() {
            let opened = self.keep_shell(writes).await?;
            let same = |old: &Kept| *lock(&old.latest) == *lock(&opened.latest);
            if kept.as_ref().is_some_and(|old| !same(old)) {
                tell(&self.shell.told);
            }
            *kept = Some(opened);
        }
        let kept = kept.as_ref().ok_or("T3 sent no threads")?;
        let news = *self.shell.told.borrow();
        Ok((news, lock(&kept.latest).clone()))
    }

    pub(crate) async fn follow_shell(&self, mut changed: impl FnMut(&Value)) {
        let (mut told, mut pause) = (self.shell.told.subscribe(), Pause::default());
        let mut shown = None;
        let mut since = Instant::now();
        loop {
            let known = match self.shell_as_told().await {
                Ok((news, shell)) => {
                    if shown != Some(news.version) {
                        shown = Some(news.version);
                        changed(&shell);
                    }
                    news
                }
                Err(_) if self.closed() => return,
                Err(_) => {
                    self.rest(&mut pause).await;
                    continue;
                }
            };
            let Ok(now) = told.wait_for(|now| *now != known).await.map(|now| *now) else {
                return;
            };
            if now.ends != known.ends {
                if since.elapsed() > PAUSE_MOST {
                    pause = Pause::default();
                }
                self.rest(&mut pause).await;
                since = Instant::now();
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
                tell(&told);
            }
            told.send_modify(|news| news.ends += 1);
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
    let projects = item.pointer_mut("/snapshot/projects");
    if let Some(projects) = projects.and_then(Value::as_array_mut) {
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
