use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::task::AbortHandle;
use tokio::time::Instant;

use super::client::{Client, FIRST_WAIT, PAUSE_MOST, Pause, Subscription};
use crate::host::each;
use crate::util::lock;

pub(crate) const SHELL: &str = "orchestration.subscribeShell";
const READS: [&str; 4] = ["get", "list", "read", "search"];
const APART: [&str; 2] = ["terminal.resize", "terminal.write"];

const SEQUENCE: &str = "/snapshot/snapshotSequence";
pub(crate) const RESOLVED: &str = "resolvedRepositoryIdentityRoots";

#[derive(Default)]
pub(super) struct Shell {
    kept: tokio::sync::Mutex<Option<Kept>>,
    writes: Arc<AtomicU64>,
    told: watch::Sender<News>,
}

#[derive(Default)]
struct News {
    version: u64,
    ended: u64,
}

struct Seen {
    version: u64,
    number: u64,
}

fn tell(told: &watch::Sender<News>) {
    told.send_modify(|news| news.version += 1);
}

struct Kept {
    stream: String,
    number: u64,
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
        let reads = READS.iter().any(|verb| method.starts_with(verb)) || APART.contains(&tag);
        (!reads).then(|| self.write())
    }
}

async fn apart<T: Send + 'static>(
    work: impl Future<Output = T> + Send + 'static,
) -> Result<T, String> {
    let done = tokio::spawn(work).await;
    done.map_err(|error| format!("The list of threads could not be read: {error}"))
}

impl Client {
    pub(crate) async fn shell(&self) -> Result<Arc<Value>, String> {
        Ok(self.shell_seen(true).await?.1)
    }

    pub(crate) async fn shell_from_now(&self) -> Result<Arc<Value>, String> {
        drop(self.shell.write());
        self.shell().await
    }

    async fn shell_seen(&self, after_writes: bool) -> Result<(Seen, Arc<Value>), String> {
        let client = self.clone();
        apart(async move { client.newest_shell(after_writes).await }).await?
    }

    async fn newest_shell(&self, after_writes: bool) -> Result<(Seen, Arc<Value>), String> {
        let mut kept = self.shell.kept.lock().await;
        let writes = self.shell.writes.load(Ordering::SeqCst);
        let alive = kept.as_ref().filter(|kept| self.streams(&kept.stream));
        if alive.is_none_or(|kept| after_writes && kept.writes != writes) {
            let known = alive.map(|kept| lock(&kept.latest).clone());
            let number = kept.as_ref().map_or(1, |old| old.number + 1);
            let opened = self.keep_shell(number, writes, known).await?;
            let same = |old: &Kept| same_records(&lock(&old.latest), &lock(&opened.latest));
            if kept.as_ref().is_some_and(|old| !same(old)) {
                tell(&self.shell.told);
            }
            *kept = Some(opened);
        }
        let kept = kept.as_ref().ok_or("T3 sent no threads")?;
        let seen = Seen {
            version: self.shell.told.borrow().version,
            number: kept.number,
        };
        Ok((seen, lock(&kept.latest).clone()))
    }

    async fn ended(&self, seen: &Seen) -> bool {
        let number = seen.number;
        if self.shell.told.borrow().ended < number {
            return false;
        }
        let client = self.clone();
        let replaced = apart(async move {
            let kept = client.shell.kept.lock().await;
            kept.as_ref()
                .is_some_and(|kept| kept.number != number && client.streams(&kept.stream))
        });
        !replaced.await.unwrap_or_default()
    }

    pub(crate) async fn follow_shell(&self, mut changed: impl FnMut(&Value)) {
        let (mut told, mut pause) = (self.shell.told.subscribe(), Pause::default());
        let mut shown = None;
        let mut since = Instant::now();
        loop {
            let known = match self.shell_seen(false).await {
                Ok((seen, shell)) => {
                    if shown != Some(seen.version) {
                        shown = Some(seen.version);
                        changed(&shell);
                    }
                    seen
                }
                Err(_) if self.closed() => return,
                Err(_) => {
                    self.rest(&mut pause).await;
                    continue;
                }
            };
            let news = |now: &News| now.version != known.version || now.ended >= known.number;
            if told.wait_for(news).await.is_err() {
                return;
            }
            if self.ended(&known).await {
                if since.elapsed() > PAUSE_MOST {
                    pause = Pause::default();
                }
                self.rest(&mut pause).await;
                since = Instant::now();
            }
        }
    }

    async fn keep_shell(
        &self,
        number: u64,
        writes: u64,
        known: Option<Arc<Value>>,
    ) -> Result<Kept, String> {
        let newer = match known {
            Some(known) => self.newer_shell(known).await,
            None => None,
        };
        let (mut stream, first) = match newer {
            Some(newer) => newer,
            None => {
                let mut stream = self.once(SHELL, json!({}))?;
                let first = tokio::time::timeout(FIRST_WAIT, whole(&mut stream)).await;
                let first = first.ok().flatten().ok_or("T3 sent no threads")?;
                (stream, Arc::new(first))
            }
        };
        let latest = Arc::new(Mutex::new(first));
        let (id, shown) = (stream.id().to_owned(), latest.clone());
        let told = self.shell.told.clone();
        let task = tokio::spawn(async move {
            while let Some(item) = stream.recv().await {
                take_in(&mut lock(&shown), item);
                tell(&told);
            }
            told.send_modify(|news| news.ended = news.ended.max(number));
        });
        Ok(Kept {
            stream: id,
            number,
            writes,
            latest,
            task: task.abort_handle(),
        })
    }

    async fn newer_shell(&self, known: Arc<Value>) -> Option<(Subscription, Arc<Value>)> {
        let after = known.pointer(SEQUENCE)?.as_u64()?;
        let resume = json!({"afterSequence": after, "requestCompletionMarker": true});
        let mut stream = self.once(SHELL, resume).ok()?;
        let newer = tokio::time::timeout(FIRST_WAIT, caught_up(&mut stream, known)).await;
        Some((stream, newer.ok()??))
    }
}

async fn caught_up(stream: &mut Subscription, mut shell: Arc<Value>) -> Option<Arc<Value>> {
    loop {
        let item = stream.recv().await?;
        if item["kind"] == "snapshot-required" {
            return None;
        }
        let complete = item["kind"] == "synchronized" || is_whole(&item);
        take_in(&mut shell, item);
        if complete {
            return Some(shell);
        }
    }
}

async fn whole(stream: &mut Subscription) -> Option<Value> {
    loop {
        let item = stream.recv().await?;
        if is_whole(&item) {
            return Some(item);
        }
    }
}

fn is_whole(item: &Value) -> bool {
    let [threads, projects] = ["threads", "projects"].map(|list| &item["snapshot"][list]);
    let records = |list: &Value| {
        let list = list.as_array();
        list.is_some_and(|list| list.iter().all(|record| record["id"].is_string()))
    };
    item[RESOLVED].is_null() && records(threads) && (projects.is_null() || records(projects))
}

fn same_records(one: &Value, other: &Value) -> bool {
    ["threads", "projects"]
        .iter()
        .all(|list| one["snapshot"][list] == other["snapshot"][list])
}

fn take_in(kept: &mut Arc<Value>, mut item: Value) {
    if is_whole(&item) {
        *kept = Arc::new(item);
        return;
    }
    if item["snapshot"].is_object() && item[RESOLVED].is_null() {
        return;
    }
    let shell = &mut Arc::make_mut(kept)["snapshot"];
    let reached = item["sequence"]
        .as_u64()
        .or(item["throughSequence"].as_u64());
    if shell["snapshotSequence"].as_u64() < reached && !shell["snapshotSequence"].is_null() {
        shell["snapshotSequence"] = reached.into();
    }
    let active = item["location"] != "archive";
    let projects = item.pointer_mut("/snapshot/projects");
    if let Some(projects) = projects.and_then(Value::as_array_mut) {
        for project in projects {
            put(&mut shell["projects"], project.take());
        }
        resolve(shell, &item[RESOLVED]);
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
        resolve(shell, &Value::Null);
    } else if active && item["threadId"].is_string() {
        drop_from(&mut shell["threads"], &item["threadId"]);
    }
}

fn resolve(shell: &mut Value, more: &Value) {
    let told: HashSet<&Value> = each(&shell[RESOLVED]).chain(each(more)).collect();
    let resolved: Vec<Value> = each(&shell["projects"])
        .map(|project| &project["workspaceRoot"])
        .filter(|root| told.contains(root))
        .cloned()
        .collect();
    if !each(&shell[RESOLVED]).eq(&resolved) {
        shell[RESOLVED] = resolved.into();
    }
}

fn put(list: &mut Value, record: Value) {
    if let Some(list) = list.as_array_mut()
        && record["id"].is_string()
    {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::fake_t3::{Fake, chunk, ok};
    use crate::tests::{WAIT, within};

    fn news(id: &str) -> tokio_tungstenite::tungstenite::Message {
        chunk(
            id,
            vec![json!({"snapshot": {"projects": [], "threads": []}})],
        )
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_stream_that_ends_before_its_news_are_told_is_asked_for_again() {
        let asked = AtomicU64::new(0);
        let fake = Fake::start(move |tag, _, id| match tag {
            SHELL if asked.fetch_add(1, Ordering::SeqCst) == 0 => {
                vec![news(id), ok(id, json!({}))]
            }
            SHELL => vec![news(id)],
            _ => vec![],
        })
        .await;
        let client = fake.client().await;
        let mut told = client.shell.told.subscribe();
        let (release, released) = std::sync::mpsc::channel::<()>();
        let follower = client.clone();
        let (runtime, (ends, ended)) = (
            tokio::runtime::Handle::current(),
            tokio::sync::oneshot::channel(),
        );
        std::thread::spawn(move || {
            runtime.block_on(follower.follow_shell(|_| {
                let _ = released.recv_timeout(WAIT);
            }));
            let _ = ends.send(());
        });
        within("the end of the first stream", async {
            told.wait_for(|news| news.ended == 1).await.map(drop)
        })
        .await
        .unwrap();
        assert_eq!(fake.payloads(SHELL).len(), 1);
        release.send(()).unwrap();
        fake.received(SHELL, 2).await;
        drop(release);
        client.close();
        within("the end of the follower", ended).await.unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn only_the_end_of_the_newest_stream_asks_for_a_pause() {
        let asked = AtomicU64::new(0);
        let fake = Fake::start(move |_, _, id| {
            let first = asked.fetch_add(1, Ordering::SeqCst) == 0;
            first.then(|| news(id)).into_iter().collect()
        })
        .await;
        let client = fake.client().await;
        let ended = async |stream| {
            let mut told = client.shell.told.subscribe();
            let end = told.wait_for(|news| news.ended == stream);
            within("the end of a stream", end).await.map(drop).unwrap();
        };
        let (old, _) = client.shell_seen(true).await.unwrap();
        let first = fake.request_id(SHELL);
        client.shell.write().done();
        let replacing = async {
            fake.received(SHELL, 2).await;
            fake.answer(ok(&first, json!({})));
            ended(1).await;
            fake.answer(news(&fake.request_id(SHELL)));
        };
        let (new, ()) = tokio::join!(client.shell_seen(true), replacing);
        let (new, _) = new.unwrap();
        assert!(!client.ended(&old).await && !client.ended(&new).await);
        fake.answer(ok(&fake.request_id(SHELL), json!({})));
        ended(2).await;
        assert!(client.ended(&new).await);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_follower_left_alone_while_it_reads_holds_nobody_up() {
        let asked = AtomicU64::new(0);
        let fake = Fake::start(move |_, _, id| {
            let first = asked.fetch_add(1, Ordering::SeqCst) == 0;
            first.then(|| news(id)).into_iter().collect()
        })
        .await;
        let client = fake.client().await;
        client.shell().await.unwrap();
        let mut told = client.shell.told.subscribe();
        fake.answer(ok(&fake.request_id(SHELL), json!({})));
        let ended = told.wait_for(|news| news.ended == 1);
        within("the end of the stream", ended)
            .await
            .map(drop)
            .unwrap();
        let mut follower = std::pin::pin!(client.follow_shell(|_| {}));
        tokio::select! {
            () = &mut follower => panic!("the follower goes on"),
            () = fake.received(SHELL, 2) => {}
        }
        fake.answer(news(&fake.request_id(SHELL)));
        within("the list of threads", client.shell()).await.unwrap();
    }

    #[tokio::test]
    async fn a_pause_ends_with_the_connection() {
        let fake = Fake::start(|_, _, _| vec![]).await;
        let client = fake.client().await;
        tokio::time::pause();
        let (asked, mut pause) = (Instant::now(), Pause::default());
        tokio::join!(client.rest(&mut pause), async { client.close() });
        assert!(asked.elapsed().is_zero(), "{:?}", asked.elapsed());
        client.rest(&mut pause).await;
        assert!(asked.elapsed().is_zero(), "{:?}", asked.elapsed());
    }
}
