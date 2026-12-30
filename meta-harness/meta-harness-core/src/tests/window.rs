use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::fake_t3::chunk;
use super::thread::{SUBSCRIBE, attach};
use super::{assert_refused, until, within};
use crate::harness::run;
use crate::harness::there::{Asked, SETUP, Staged, There, WINDOW, at, is_hidden};
use crate::thread::{Reach, Snapshot, Thread};
use crate::{ChatItem, ItemId};

struct Host {
    t3: Staged,
    thread: Thread,
}

impl std::ops::Deref for Host {
    type Target = Staged;

    fn deref(&self) -> &Staged {
        &self.t3
    }
}

impl Host {
    async fn open(there: There) -> Self {
        let host = Self::attach(there).await;
        host.settled().await;
        host
    }

    async fn attach(there: There) -> Self {
        let t3 = Staged::start(there).await;
        let thread = attach(&t3.fake).await;
        Self { t3, thread }
    }

    async fn paged(there: There) -> (Self, mpsc::UnboundedReceiver<Asked>) {
        let t3 = Staged::start(there).await;
        let pages = t3.hold_pages();
        let thread = attach(&t3.fake).await;
        (Self { t3, thread }, pages)
    }

    async fn settled(&self) {
        let (sequence, prompts) = {
            let there = self.there.lock().unwrap();
            let shown = there.runs.iter().filter(|run| !is_hidden(run));
            (there.sequence, shown.count())
        };
        until(format!("event {sequence} and the older messages"), || {
            let turns = self.thread.snapshot().turns;
            let known = turns.iter().filter(|turn| !turn.prompt.is_empty());
            self.thread.applied() == sequence
                && self.thread.is_recalled()
                && known.count() == prompts
        })
        .await;
    }

    async fn tell(&self, change: impl FnOnce(&mut There) -> Vec<Value>) {
        self.change(change);
        self.send(usize::MAX);
        self.settled().await;
    }

    async fn complete(&self) -> Snapshot {
        let whole = self.thread.snapshot_through(&Reach::Start);
        within("the whole thread", whole).await.unwrap()
    }

    async fn unwindowed(&self) -> Self {
        let there = {
            let there = self.there.lock().unwrap();
            There {
                sequence: there.sequence,
                runs: there.runs.clone(),
                items: there.items.clone(),
                messages: there.messages.clone(),
                requests: there.requests.clone(),
                checkpoints: there.checkpoints.clone(),
                size: usize::MAX,
                ..There::default()
            }
        };
        Self::open(there).await
    }
}

fn plain(items: &[ChatItem]) -> Vec<Value> {
    let bare = |item: &ChatItem| {
        json!(ChatItem {
            id: ItemId(0),
            ..item.clone()
        })
    };
    items.iter().map(bare).collect()
}

fn in_order(mut snapshot: Snapshot) -> Snapshot {
    let requests = &mut snapshot.requests;
    requests.sort_by(|one, other| one.id.0.cmp(&other.id.0));
    let tasks = &mut snapshot.activity.background;
    tasks.sort_by(|one, other| one.id.cmp(&other.id));
    snapshot
}

async fn assert_same(host: &Host, when: &str) {
    let there = host.unwindowed().await;
    let then = in_order(there.thread.snapshot());
    until(format!("what is open: {when}"), || {
        let now = in_order(host.thread.snapshot());
        now.requests == then.requests && now.activity.background == then.activity.background
    })
    .await;
    let now = in_order(host.complete().await);
    assert_eq!((now.earlier.as_ref(), then.earlier.as_ref()), (None, None));
    let (shown, true_items) = (plain(&now.transcript), plain(&then.transcript));
    for (shown, item) in shown.iter().zip(&true_items) {
        assert_eq!(shown, item, "{when}");
    }
    assert_eq!(shown.len(), true_items.len(), "{when}");
    assert_eq!(now.activity, then.activity, "{when}");
    assert_eq!(now.turns, then.turns, "{when}");
    let (statistics, record) = (host.thread.statistics(), host.thread.record());
    assert_eq!(statistics.await, there.thread.statistics().await, "{when}");
    assert_eq!(record.await, there.thread.record().await, "{when}");
}

fn long(turns: usize, commands: usize) -> There {
    let mut there = There::new();
    for run in 0..turns {
        there.begin();
        for _ in 0..commands {
            there.command(run, "completed");
        }
    }
    there
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_holds_what_happened_while_it_was_read() {
    let host = Host::open(long(4, 3)).await;
    let cursor = host.thread.snapshot().earlier.unwrap();
    let mut pages = host.hold_pages();
    let news = async {
        let mut asked = within("the page", pages.recv()).await.unwrap();
        host.read(&mut asked);
        host.tell(|there| {
            let known = json!("turn-item:provider:i2003");
            vec![there.end(&known, 1), there.command(1, "completed")]
        })
        .await;
        host.answer(asked);
    };
    let (page, ()) = tokio::join!(host.thread.earlier(&cursor), news);
    let page = page.unwrap().0;
    let ended: Vec<_> = page
        .items
        .iter()
        .filter(|item| item.turn.0 == 2)
        .map(|item| (&*item.text, item.status))
        .collect();
    let completed = Some(crate::ItemStatus::Completed);
    let failed = Some(crate::ItemStatus::Failed);
    assert_eq!(
        ended,
        [("ended with 1", failed), ("", completed), ("", completed)],
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_written_while_an_older_message_is_read_belongs_to_it() {
    let mut there = long(1, 0);
    there.deltas = true;
    there.answer(0);
    there.write("one ");
    for _ in 0..WINDOW {
        there.command(0, "completed");
    }
    let (host, mut pages) = Host::paged(there).await;
    let mut asked = within("the page", pages.recv()).await.unwrap();
    host.read(&mut asked);
    host.change(|there| there.write("two "));
    host.send(1);
    let sequence = host.there.lock().unwrap().sequence;
    until("the text".to_owned(), || host.thread.applied() == sequence).await;
    host.there.lock().unwrap().asked = None;
    host.answer(asked);
    host.settled().await;
    let written = async || {
        let whole = host.complete().await.transcript;
        whole
            .iter()
            .map(|item| item.text.clone())
            .collect::<Vec<_>>()
    };
    assert!(written().await.contains(&"one two ".to_owned()));
    host.tell(|there| there.write("three ")).await;
    assert!(written().await.contains(&"one two three ".to_owned()));
    assert_eq!(host.there.lock().unwrap().windows, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_from_an_old_cursor_hides_nothing_between_it_and_the_window() {
    let mut there = long(2, 0);
    there.deltas = true;
    there.answer(1);
    there.write("one ");
    there.begin();
    for _ in 0..WINDOW {
        there.command(2, "completed");
    }
    let (host, mut pages) = Host::paged(there).await;
    let recall = within("the first page", pages.recv()).await.unwrap();
    let old = async {
        let asked = within("the old page", pages.recv()).await.unwrap();
        host.answer(asked);
    };
    let (page, ()) = tokio::join!(host.thread.earlier("2001"), old);
    page.unwrap();
    host.there.lock().unwrap().asked = None;
    host.answer(recall);
    host.settled().await;
    host.tell(|there| there.write("two ")).await;
    let whole = host.complete().await.transcript;
    assert!(whole.iter().any(|item| item.text == "one two "));
    assert_eq!(host.there.lock().unwrap().windows, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_broken_page_ends_a_read_and_never_the_thread() {
    let mut there = long(2, 0);
    there.deltas = true;
    there.answer(0);
    there.write("one ");
    there.begin();
    for _ in 0..WINDOW {
        there.command(2, "completed");
    }
    let (host, mut pages) = Host::paged(there).await;
    let recall = within("the first page", pages.recv()).await.unwrap();
    host.change(|there| there.write("two "));
    host.send(usize::MAX);
    let broken = |cursor: Option<&str>| {
        json!({"snapshotSequence": host.there.lock().unwrap().sequence, "items": [],
            "hasMoreHistory": true, "nextCursor": cursor})
    };
    let reads = |reach: Reach| {
        let thread = host.thread.clone();
        tokio::spawn(async move { thread.snapshot_through(&reach).await })
    };
    let read = reads(Reach::Start);
    let asked = within("a page", pages.recv()).await.unwrap();
    asked.answer.send(broken(None)).unwrap();
    assert_refused(read.await.unwrap(), "cursor");
    let mut read = reads(Reach::Start);
    let circle = async {
        for next in ["1500", "1400", "1300"].iter().cycle() {
            tokio::select! {
                ended = &mut read => return ended.unwrap().unwrap_err(),
                asked = pages.recv() => {
                    let _ = asked.unwrap().answer.send(broken(Some(next)));
                }
            }
        }
        unreachable!("a cycle has no end")
    };
    let error = within("the end of a circle", circle).await;
    assert!(error.contains("same page"), "{error}");
    host.there.lock().unwrap().asked = None;
    let _ = recall.answer.send(broken(None));
    host.settled().await;
    let written = |item: &ChatItem| item.text == "one two ";
    let whole = host.complete().await.transcript;
    assert!(whole.iter().any(written));
    assert_eq!(host.there.lock().unwrap().windows, 1);

    let (_, mut events) = host.thread.subscribe_through(&Reach::Window).await.unwrap();
    let mut window = host.there.lock().unwrap().window();
    window["historyCursor"] = Value::Null;
    host.fake.push(SUBSCRIBE, vec![window]);
    let ended = async { while events.recv().await.is_some() {} };
    within("the end of the events", ended).await;
    assert!(host.thread.snapshot().earlier.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_told_above_the_window_is_not_sent_again() {
    let mut there = long(4, 1);
    let mut steer = there.fresh(0, "user_message", "completed");
    steer["messageId"] = json!("steer");
    steer["text"] = json!("go on");
    there.put(steer);
    let (asked, mut pages) = mpsc::unbounded_channel();
    there.asked = Some(asked);
    let host = Host::attach(there).await;
    let asked = within("the page", pages.recv()).await.unwrap();
    host.there.lock().unwrap().asked = None;
    let sent = || {
        let dispatched = host.fake.payloads("orchestration.dispatchCommand");
        let ids = dispatched.iter().map(|sent| sent["messageId"].clone());
        ids.collect::<Vec<_>>()
    };
    host.thread.send_once("steer", "go on", true).await.unwrap();
    assert_eq!(sent(), Vec::<Value>::new());
    host.thread.send_once("new", "go on", true).await.unwrap();
    assert_eq!(sent(), ["new"]);
    host.answer(asked);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_goes_to_the_provider_thread_that_asked_last_whatever_is_read_after_it() {
    let mut there = long(5, 3);
    for (run, provider) in [(0, "first"), (2, "last")] {
        let mut asked = there.fresh(run, "system_notice", "completed");
        asked["mcpSignIn"] = json!({"server": "Linear"});
        asked["providerThreadId"] = json!(provider);
        there.put(asked);
    }
    let host = Host::open(there).await;
    for _ in 0..2 {
        let mut cursor = host.thread.snapshot().earlier;
        while let Some(from) = cursor {
            cursor = host.thread.earlier(&from).await.unwrap().0.cursor;
        }
        host.thread.start_mcp_sign_in("Linear").await.unwrap_err();
    }
    let asked = host.fake.payloads("provider.mcpSignIn.start");
    let threads: Vec<_> = asked
        .iter()
        .map(|asked| &asked["providerThreadId"])
        .collect();
    assert_eq!(threads, ["last", "last"]);
    let whole = host.complete().await.transcript;
    let old = whole.iter().find(|item| item.turn.0 == 1).unwrap().id.0 + 1;
    let _output = host.thread.command_output(ItemId(old)).await.unwrap();
    let output = "orchestration.subscribeCommandOutput";
    host.fake.received(output, 1).await;
    assert_eq!(
        host.fake.payloads(output),
        [json!({"threadId": "thread-1", "itemId": "turn-item:provider:i1002"})]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_revert_of_what_a_client_names_does_not_read_the_whole_thread() {
    let host = Host::open(long(8, 3)).await;
    let cursor = host.thread.snapshot().earlier.unwrap();
    let read = host.thread.earlier(&cursor).await.unwrap().0;
    let named = read.items[0].turn.0;
    while host.thread.snapshot().turns.len() as u64 >= named {
        host.tell(|there| there.undo().into_iter().collect()).await;
    }
    let again = host.thread.snapshot_through(&read.from.unwrap()).await;
    assert!(again.unwrap().earlier.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_older_prompt_from_a_page_never_replaces_a_newer_one() {
    let mut there = long(4, 1);
    let (asked, mut pages) = mpsc::unbounded_channel();
    there.asked = Some(asked);
    let host = Host::attach(there).await;
    let mut asked = within("the page", pages.recv()).await.unwrap();
    host.read(&mut asked);
    let mut prompt = host.there.lock().unwrap().own().next().unwrap().clone();
    prompt["text"] = json!("ask anew");
    host.change(|there| vec![there.put(prompt)]);
    host.send(usize::MAX);
    let sequence = host.there.lock().unwrap().sequence;
    until("the news".to_owned(), || host.thread.applied() == sequence).await;
    host.there.lock().unwrap().asked = None;
    host.answer(asked);
    host.settled().await;
    assert_eq!(host.thread.snapshot().turns[0].prompt, "ask anew");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_still_starting_does_not_hide_the_failed_setup() {
    let mut there = long(1, 2 * WINDOW);
    there.runs.push(run("r2", 2, "starting", "m2"));
    there.setup = Some(json!({"threadId": "thread-1", "phase": "failed",
        "startedAt": at(0), "endedAt": null, "stages": [], "sequence": 1, "attemptId": "one"}));
    let host = Host::attach(there).await;
    let recalled = host.thread.send_once("new", "go on", true);
    within("the older messages", recalled).await.unwrap();
    let is_shown = || host.thread.snapshot().activity.setup.is_some();
    until("the failed setup".to_owned(), is_shown).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn statistics_count_what_is_current_and_read_the_thread_only_when_it_changed() {
    let host = Host::open(long(4, 3)).await;
    let calls = async || host.thread.statistics().await.unwrap().tools[0].succeeded;
    let more = |there: &mut There| vec![there.command(0, "completed")];
    let old = host.there.lock().unwrap().whole();
    host.tell(more).await;
    let (unsent, mut wholes) = mpsc::unbounded_channel();
    host.there.lock().unwrap().held_whole = Some(unsent);
    let outdated = async {
        wholes.recv().await.unwrap();
        let id = host.fake.request_id(SUBSCRIBE);
        host.fake.answer(chunk(&id, vec![old]));
    };
    assert_eq!(tokio::join!(outdated, calls()).1, 13);

    host.tell(more).await;
    let (unsent, mut wholes) = mpsc::unbounded_channel();
    host.there.lock().unwrap().held_whole = Some(unsent);
    let change = async {
        let whole = wholes.recv().await.unwrap();
        host.tell(more).await;
        host.fake.answer(whole);
    };
    tokio::join!(change, calls());
    assert_eq!(calls().await, 15);

    let read = host.there.lock().unwrap().wholes;
    host.tell(|there| vec![there.command(3, "completed")]).await;
    assert_eq!(calls().await, 16);
    assert_eq!(host.there.lock().unwrap().wholes, read);
}

#[test]
fn a_missing_set_is_not_told_again_where_a_newer_page_tells_it() {
    let mut items = Vec::new();
    crate::service::sets::tell_missing(&mut items, true, 4, 4);
    assert!(items.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_newest_turn_longer_than_the_window_keeps_its_prompt() {
    let mut there = long(1, 1);
    there.begin();
    for _ in 0..4 * WINDOW {
        there.command(1, "completed");
    }
    let setup = |phase: &str, ended: Value| {
        json!({"threadId": "thread-1", "phase": phase, "startedAt": at(0), "endedAt": ended,
            "stages": [], "sequence": 1, "attemptId": "one"})
    };
    there.setup = Some(setup("running", Value::Null));
    let host = Host::open(there).await;
    let is_set_up = || host.thread.snapshot().activity.setup.is_some();
    until("the setup".to_owned(), is_set_up).await;
    host.fake.push(SETUP, vec![setup("failed", json!(at(0)))]);
    until("no setup from before the turn".to_owned(), || !is_set_up()).await;
    host.there.lock().unwrap().setup = None;
    let now = host.thread.snapshot();
    assert_eq!(now.transcript.len(), WINDOW);
    let prompts: Vec<_> = now.turns.iter().map(|turn| &*turn.prompt).collect();
    assert_eq!(prompts, ["ask 1", "ask 2"]);
    assert_same(&host, "opened").await;
}
