use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::fake_t3::{Fake, chunk, fail, ok};
use super::linked_model::Shown;
use super::thread::{SUBSCRIBE, attach, event, projection, run};
use super::within;
use crate::event::AgentEvent;
use crate::thread::Thread;
use crate::thread::linked::{LIMITS, Limits, LinkedThreadFrames};
use crate::{
    CommandOutputKind, EarlierTurns, ItemId, LinkedThreadFrame, LinkedThreadProblem,
    LinkedThreadView,
};

pub(super) const LINKED: &str = "peerLinks.subscribeThread";
pub(super) const HISTORY: &str = "peerLinks.threadHistoryPage";
const ITEM: &str = "peerLinks.threadItem";

fn said(id: &str, ordinal: u64, text: &str) -> Value {
    json!({"id": id, "threadId": "there", "runId": "r", "type": "assistant_message", "status": "completed",
        "ordinal": ordinal, "text": text, "streaming": false})
}

fn asked(id: &str, ordinal: u64, text: &str) -> Value {
    json!({"id": id, "threadId": "there", "runId": "r", "type": "user_message", "status": "completed",
        "ordinal": ordinal, "text": text, "messageId": format!("m-{id}"), "inputIntent": "turn_start",
        "createdBy": "user"})
}

fn window(sequence: u64, items: Vec<Value>, cursor: Option<&str>) -> Value {
    let mut there = projection(json!({"runs": [run("r", 1, "running", "m")], "turnItems": items}));
    there["thread"]["id"] = json!("there");
    there["thread"]["title"] = json!("Look there");
    json!({"kind": "snapshot", "snapshotSequence": sequence, "projection": there,
        "hasMoreHistory": cursor.is_some(), "historyCursor": cursor, "latestLocalTurnOrdinal": 9})
}

pub(super) fn row(visibility: &str, item: Value) -> Value {
    json!({"visibility": visibility, "position": 0, "sourceThreadId": "there",
        "sourceItemId": item["id"], "item": item})
}

fn page(items: Vec<Value>, next: Option<&str>) -> Value {
    json!({"snapshotSequence": 5, "items": items, "hasMoreHistory": next.is_some(), "nextCursor": next})
}

fn unreachable() -> Value {
    json!([{"_tag": "Fail", "error": {"_tag": "PeerLinkThreadReadError", "reason": "unreachable",
        "label": "Studio", "message": "Studio did not answer."}}])
}

type Answer = Vec<tokio_tungstenite::tungstenite::Message>;

pub(super) async fn parent(
    answer: impl Fn(&str, &Value, &str) -> Option<Answer> + Send + 'static,
) -> (Fake, Thread) {
    let here = projection(json!({"subagents": [{"id": "s", "status": "running",
        "remoteChild": {"environmentId": "studio", "label": "Studio", "threadId": "there"}}]}));
    let first = json!({"kind": "snapshot", "snapshotSequence": 1, "projection": here});
    let fake = Fake::start(move |tag, payload, id| match tag {
        SUBSCRIBE => vec![chunk(id, vec![first.clone()])],
        _ => answer(tag, payload, id).unwrap_or_else(|| vec![ok(id, json!({}))]),
    })
    .await;
    let thread = attach(&fake).await;
    (fake, thread)
}

fn open(thread: &Thread, through: Option<&str>) -> LinkedThreadFrames {
    open_keeping(LIMITS.bytes, thread, through)
}

fn open_keeping(bytes: usize, thread: &Thread, through: Option<&str>) -> LinkedThreadFrames {
    thread
        .linked_thread_within(
            "studio",
            "there",
            through.map(str::to_owned),
            Limits {
                retry: Duration::from_millis(50),
                bytes,
                ..LIMITS
            },
        )
        .unwrap()
}

async fn next(frames: &mut LinkedThreadFrames) -> LinkedThreadFrame {
    within("the next frame", frames.recv())
        .await
        .expect("the subagent is still read")
}

async fn find<T>(
    frames: &mut LinkedThreadFrames,
    what: &str,
    mut pick: impl FnMut(LinkedThreadFrame) -> Option<T>,
) -> T {
    within(what, async {
        loop {
            let frame = frames.recv().await.expect("the subagent is still read");
            if let Some(found) = pick(frame) {
                return found;
            }
        }
    })
    .await
}

async fn view(frames: &mut LinkedThreadFrames) -> LinkedThreadView {
    find(frames, "a view", |frame| match frame {
        LinkedThreadFrame::View(view) => Some(*view),
        _ => None,
    })
    .await
}

async fn loaded(frames: &mut LinkedThreadFrames) -> LinkedThreadView {
    find(frames, "all that is on its way", |frame| match frame {
        LinkedThreadFrame::View(view) if view.earlier != EarlierTurns::Loading => Some(*view),
        _ => None,
    })
    .await
}

async fn told(frames: &mut LinkedThreadFrames, wanted: LinkedThreadFrame) {
    let what = format!("{wanted:?}");
    find(frames, &what, |frame| (frame == wanted).then_some(())).await;
}

async fn earlier(thread: &Thread, frames: &mut LinkedThreadFrames) -> LinkedThreadView {
    thread.linked_thread_earlier("studio", "there").unwrap();
    loaded(frames).await
}

fn texts(view: &LinkedThreadView) -> Vec<&str> {
    let transcript = &view.snapshot.transcript;
    transcript.iter().map(|item| item.text.as_str()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_subagent_on_a_linked_host_is_read_through_the_threads_host_while_it_is_open() {
    let (fake, thread) = parent(|tag, _, id| {
        (tag == LINKED).then(|| vec![chunk(id, vec![window(5, vec![said("a", 1, "Hi")], None)])])
    })
    .await;
    for (environment, there) in [("studio", "other"), ("elsewhere", "there")] {
        assert!(thread.linked_thread(environment, there, None).is_err());
    }
    assert!(thread.linked_thread_earlier("studio", "there").is_err());

    let mut frames = open(&thread, None);
    let read = view(&mut frames).await;
    assert_eq!(read.title, "Look there");
    assert_eq!(texts(&read), ["Hi"]);
    assert_eq!(read.earlier, EarlierTurns::None);
    assert_eq!(
        fake.payloads(LINKED),
        [json!({"environmentId": "studio", "threadId": "there", "ifSnapshotMatches": null})]
    );

    let mut second = open(&thread, None);
    assert_eq!(view(&mut second).await, read);
    drop(second);

    let mut done = run("r", 1, "completed", "m");
    done["completedAt"] = json!("2026-11-15T10:00:09.000Z");
    fake.push(
        LINKED,
        vec![
            event(6, "turn-item.updated", said("b", 10, "More")),
            event(7, "run.updated", done),
            event(
                8,
                "thread.updated",
                json!({"id": "there", "title": "Looked"}),
            ),
        ],
    );
    let LinkedThreadFrame::Event(started) = next(&mut frames).await else {
        panic!("the new reply comes first")
    };
    assert!(matches!(started.event, AgentEvent::ItemStarted { .. }));
    let mut completed = false;
    find(&mut frames, "the new title", |frame| {
        completed |= matches!(
            &frame,
            LinkedThreadFrame::Turns(turns) if turns[0].status == crate::TurnStatus::Completed
        );
        (frame == LinkedThreadFrame::Title("Looked".to_owned())).then_some(())
    })
    .await;
    assert!(completed);
    assert_eq!(fake.payloads(LINKED).len(), 1);

    let request = fake.request_id(LINKED);
    drop(frames);
    fake.interrupted(&request).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_linked_host_that_does_not_answer_is_asked_again_and_what_was_read_stays() {
    let offline = Arc::new(AtomicBool::new(false));
    let gone = offline.clone();
    let (fake, thread) = parent(move |tag, payload, id| {
        (tag == LINKED).then(|| match payload["ifSnapshotMatches"].as_str() {
            _ if gone.load(Ordering::SeqCst) => vec![fail(id, unreachable())],
            Some("h1") => vec![chunk(id, vec![json!({"kind": "synchronized"})])],
            _ => {
                let mut first = window(5, vec![said("a", 1, "Hi")], None);
                first["snapshotHash"] = json!("h1");
                vec![chunk(id, vec![first])]
            }
        })
    })
    .await;
    offline.store(true, Ordering::SeqCst);
    let mut frames = open(&thread, None);
    let LinkedThreadFrame::Failure(Some(failure)) = next(&mut frames).await else {
        panic!("the failure is told")
    };
    assert_eq!(
        (failure.problem, failure.label.as_deref()),
        (LinkedThreadProblem::Unreachable, Some("Studio"))
    );
    assert_eq!(failure.message, "Studio did not answer.");
    offline.store(false, Ordering::SeqCst);
    let read = view(&mut frames).await;
    assert_eq!(texts(&read), ["Hi"]);

    let asked = fake.payloads(LINKED).len();
    offline.store(true, Ordering::SeqCst);
    fake.push(LINKED, vec![json!({"kind": "synchronized"})]);
    fake.drop_connection();
    find(&mut frames, "the failure", |frame| {
        matches!(frame, LinkedThreadFrame::Failure(Some(_))).then_some(())
    })
    .await;
    let mut late = open(&thread, None);
    assert_eq!(texts(&view(&mut late).await), ["Hi"]);
    offline.store(false, Ordering::SeqCst);
    told(&mut frames, LinkedThreadFrame::Failure(None)).await;
    let last = fake.payloads(LINKED).split_off(asked);
    assert_eq!(last.last().unwrap()["ifSnapshotMatches"], "h1");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_read_names_its_reason_and_waits_for_the_person() {
    let error = Arc::new(Mutex::new(json!({"_tag": "PeerLinkThreadReadError",
        "reason": "expired", "label": "Studio", "message": "The link expired."})));
    let told = error.clone();
    let (fake, thread) = parent(move |tag, _, id| {
        (tag == LINKED).then(|| {
            let error = told.lock().unwrap().clone();
            vec![fail(
                id,
                json!([{"_tag": "Interrupt"}, {"_tag": "Fail", "error": error}]),
            )]
        })
    })
    .await;
    let mut frames = open(&thread, None);
    let mut problem = async || match next(&mut frames).await {
        LinkedThreadFrame::Failure(Some(failure)) => (failure.problem, failure.message),
        other => panic!("{other:?}"),
    };
    let expired = (LinkedThreadProblem::Expired, "The link expired.".to_owned());
    assert_eq!(problem().await, expired);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(fake.payloads(LINKED).len(), 1);

    *error.lock().unwrap() = json!({"message": "Unknown request"});
    let _again = open(&thread, None);
    let unknown = (LinkedThreadProblem::Unknown, "Unknown request".to_owned());
    assert_eq!(problem().await, unknown);
}

#[tokio::test(flavor = "multi_thread")]
async fn earlier_turns_load_up_to_a_prompt_and_come_back_after_a_new_window() {
    let pages = |tag: &str, payload: &Value, id: &str| match (tag, payload["cursor"].as_str()) {
        (LINKED, _) => Some(vec![chunk(
            id,
            vec![window(5, vec![said("d", 8, "four")], Some("c3"))],
        )]),
        (HISTORY, Some("c3")) => Some(vec![ok(
            id,
            page(vec![row("local", said("c", 7, "three"))], Some("c2")),
        )]),
        (HISTORY, Some("c2")) => Some(vec![ok(
            id,
            page(
                vec![
                    row("local", asked("b", 6, "two")),
                    row("local", said("c", 7, "older three")),
                ],
                Some("c1"),
            ),
        )]),
        (HISTORY, Some("c1")) => Some(vec![ok(
            id,
            page(vec![row("inherited", said("a", 1, "one"))], None),
        )]),
        (HISTORY, _) => Some(vec![fail(id, unreachable())]),
        _ => None,
    };
    let (fake, thread) = parent(pages).await;
    let mut frames = open(&thread, None);
    let first = view(&mut frames).await;
    assert_eq!(
        (texts(&first), first.earlier),
        (vec!["four"], EarlierTurns::More)
    );

    thread.linked_thread_earlier("studio", "there").unwrap();
    assert_eq!(
        next(&mut frames).await,
        LinkedThreadFrame::Earlier(EarlierTurns::Loading)
    );
    let second = loaded(&mut frames).await;
    assert_eq!(texts(&second), ["two", "three", "four"]);
    assert_eq!(second.earlier, EarlierTurns::More);
    assert_eq!(second.oldest.as_deref(), Some("b"));
    let last = |view: &LinkedThreadView| view.snapshot.transcript.last().unwrap().id;
    assert_eq!(last(&second), last(&first));

    let mut late = said("z", 3, "unloaded");
    late["runId"] = json!("earlier");
    let renamed = json!({"id": "there", "title": "Still there"});
    fake.push(
        LINKED,
        vec![
            event(6, "turn-item.updated", late),
            event(7, "thread.updated", renamed),
        ],
    );
    let title = LinkedThreadFrame::Title("Still there".to_owned());
    assert_eq!(next(&mut frames).await, title);
    fake.push(
        LINKED,
        vec![window(8, vec![said("d", 8, "four")], Some("c3"))],
    );
    let again = view(&mut frames).await;
    assert_eq!(
        (texts(&again), again.earlier),
        (vec!["four"], EarlierTurns::Loading)
    );
    told(
        &mut frames,
        LinkedThreadFrame::Earlier(EarlierTurns::Failed),
    )
    .await;
    let asked = fake.payloads(HISTORY).len();
    let _late = open(&thread, Some("b"));
    fake.received(HISTORY, asked + 1).await;

    let (_other, thread) = parent(pages).await;
    let mut frames = open(&thread, Some("a"));
    assert_eq!(view(&mut frames).await.earlier, EarlierTurns::Loading);
    let whole = loaded(&mut frames).await;
    assert_eq!(texts(&whole), ["one", "two", "three", "four"]);
    assert_eq!(whole.earlier, EarlierTurns::None);
}

#[tokio::test(flavor = "multi_thread")]
async fn turns_loaded_before_come_back_when_a_new_window_replaces_the_old() {
    let sequence = Arc::new(AtomicU64::new(5));
    let now = sequence.clone();
    let (fake, thread) = parent(move |tag, payload, id| {
        let (item, next) = match (tag, payload["cursor"].as_str()) {
            (LINKED, _) => {
                let first = window(5, vec![said("d", 8, "four")], Some("c3"));
                return Some(vec![chunk(id, vec![first])]);
            }
            (HISTORY, Some("c3")) => (said("c", 7, "three"), Some("c2")),
            (HISTORY, Some("c2")) => (asked("b", 6, "two"), Some("c1")),
            (HISTORY, _) => (asked("a", 1, "one"), None),
            _ => return None,
        };
        let mut page = page(vec![row("local", item)], next);
        page["snapshotSequence"] = json!(now.load(Ordering::SeqCst));
        Some(vec![ok(id, page)])
    })
    .await;
    let mut frames = open(&thread, None);
    view(&mut frames).await;
    let asked = earlier(&thread, &mut frames).await;
    assert_eq!(texts(&asked), ["two", "three", "four"]);

    sequence.store(8, Ordering::SeqCst);
    let items = vec![said("d", 8, "four"), said("e", 9, "five")];
    fake.push(LINKED, vec![window(8, items, Some("c3"))]);
    let read = view(&mut frames).await;
    assert_eq!(
        (texts(&read), read.earlier),
        (vec!["four", "five"], EarlierTurns::Loading)
    );
    let back = loaded(&mut frames).await;
    assert_eq!(texts(&back), ["two", "three", "four", "five"]);
    assert_eq!(back.earlier, EarlierTurns::More);

    let mut late = open(&thread, Some("a"));
    let whole = find(&mut late, "the whole thread", |frame| match frame {
        LinkedThreadFrame::View(view) if view.earlier == EarlierTurns::None => Some(*view),
        _ => None,
    })
    .await;
    assert_eq!(texts(&whole), ["one", "two", "three", "four", "five"]);
    assert_eq!(view(&mut frames).await, whole);
    assert_eq!(
        fake.payloads(HISTORY),
        ["c3", "c2", "c3", "c2", "c1"].map(|cursor| json!({
            "environmentId": "studio", "threadId": "there", "cursor": cursor
        }))
    );
}

async fn waiting() -> (Fake, Thread, LinkedThreadFrames, String) {
    let (fake, thread) = parent(|tag, _, id| match tag {
        LINKED => Some(vec![chunk(
            id,
            vec![window(5, vec![said("d", 8, "now")], Some("c"))],
        )]),
        HISTORY => Some(Vec::new()),
        _ => None,
    })
    .await;
    let mut frames = open(&thread, None);
    view(&mut frames).await;
    thread.linked_thread_earlier("studio", "there").unwrap();
    fake.received(HISTORY, 1).await;
    let page = fake.request_id(HISTORY);
    (fake, thread, frames, page)
}

fn settled(id: &str, ordinal: u64, text: &str) -> Value {
    let mut item = said(id, ordinal, text);
    item["runId"] = json!("earlier");
    item
}

async fn reaches(fake: &Fake, frames: &mut LinkedThreadFrames, shown: &mut Shown, sequence: u64) {
    let title = format!("At {sequence}");
    let renamed = json!({"id": "there", "title": title});
    fake.push(LINKED, vec![event(sequence, "thread.updated", renamed)]);
    while shown.title != title {
        shown.take(next(frames).await);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn each_step_shows_its_newest_text_whether_a_page_a_kept_or_a_direct_update_told_it() {
    let (fake, thread, mut frames, asked) = waiting().await;
    let push =
        |sequence, kind: &str, record| fake.push(LINKED, vec![event(sequence, kind, record)]);
    let update = |sequence, id, ordinal, text: &str| {
        push(sequence, "turn-item.updated", settled(id, ordinal, text));
    };
    update(6, "covered", 2, "before the page");
    for sequence in 8..500 {
        update(sequence, "kept", 3, &sequence.to_string());
    }
    update(500, "direct", 4, "kept");
    push(501, "run.updated", run("earlier", 0, "running", "m"));
    update(502, "direct", 4, "direct");
    reaches(&fake, &mut frames, &mut Shown::default(), 503).await;
    let rows = [
        ("covered", 2, "in the page"),
        ("kept", 3, "old"),
        ("direct", 4, "old"),
    ];
    let rows = rows.map(|(id, ordinal, text)| row("local", settled(id, ordinal, text)));
    let mut read = page(rows.into(), Some("first"));
    read["snapshotSequence"] = json!(7);
    fake.answer(ok(&asked, read));
    fake.received(HISTORY, 2).await;
    let row = row("local", settled("ahead", 1, "ahead of its updates"));
    let mut first = page(vec![row], None);
    first["snapshotSequence"] = json!(600);
    fake.answer(ok(&fake.request_id(HISTORY), first));
    let read = loaded(&mut frames).await;
    let shown = [
        "ahead of its updates",
        "in the page",
        "499",
        "direct",
        "now",
    ];
    assert_eq!(texts(&read), shown);
    update(504, "ahead", 1, "before that page");
    reaches(&fake, &mut frames, &mut Shown::default(), 505).await;
    assert_eq!(texts(&view(&mut open(&thread, None)).await), shown);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_is_read_on_however_many_steps_have_gone_by() {
    let (fake, thread) = parent(|tag, _, id| {
        (tag == LINKED).then(|| vec![chunk(id, vec![window(5, vec![said("a", 1, "Hi")], None)])])
    })
    .await;
    let few = Limits {
        items: 10,
        ..LIMITS
    };
    let frames = thread.linked_thread_within("studio", "there", None, few);
    let (mut frames, mut shown) = (frames.unwrap(), Shown::default());
    view(&mut frames).await;
    for at in 6..66 {
        let step = said(&format!("s{at}"), at, &at.to_string());
        fake.push(LINKED, vec![event(at, "turn-item.updated", step)]);
    }
    reaches(&fake, &mut frames, &mut shown, 66).await;
    assert_eq!(shown.transcript.last().unwrap().1, "65");
    assert!(shown.transcript.len() <= 10);
}

#[tokio::test(flavor = "multi_thread")]
async fn updates_that_do_not_fit_beside_a_page_fail_it_and_it_can_be_asked_for_again() {
    let (fake, thread, mut frames, cancelled) = waiting().await;
    let text = "x".repeat(MIB);
    for at in 0..9 {
        let item = settled(&format!("z{at}"), 3, &text);
        fake.push(LINKED, vec![event(6 + at, "turn-item.updated", item)]);
    }
    told(
        &mut frames,
        LinkedThreadFrame::Earlier(EarlierTurns::Failed),
    )
    .await;
    reaches(&fake, &mut frames, &mut Shown::default(), 20).await;
    thread.linked_thread_earlier("studio", "there").unwrap();
    fake.received(HISTORY, 2).await;
    let answer = |text: &str| {
        let mut now = page(vec![row("local", asked("first", 1, text))], None);
        now["snapshotSequence"] = json!(20);
        now
    };
    fake.answer(ok(&cancelled, answer("From before")));
    fake.answer(ok(&fake.request_id(HISTORY), answer("Go")));
    let read = view(&mut frames).await;
    assert_eq!(
        (texts(&read), read.earlier),
        (vec!["Go", "now"], EarlierTurns::None)
    );
}

async fn long(items: impl Fn(u64) -> Vec<Value> + Send + 'static) -> (Fake, Thread) {
    parent(move |tag, payload, id| match tag {
        LINKED => Some(vec![chunk(
            id,
            vec![window(5, vec![said("d", 9_999, "now")], Some("1"))],
        )]),
        HISTORY => {
            let at: u64 = payload["cursor"].as_str().unwrap().parse().unwrap();
            let rows = items(at).into_iter().map(|item| row("local", item));
            let next = (at + 1).to_string();
            Some(vec![ok(id, page(rows.collect(), Some(&next)))])
        }
        _ => None,
    })
    .await
}

const MIB: usize = 1024 * 1024;

#[tokio::test(flavor = "multi_thread")]
async fn earlier_turns_stop_at_what_the_host_keeps_of_a_thread() {
    let prompt = |at: u64| vec![asked(&format!("p{at}"), 1, "Go")];
    let (fake, thread) = long(prompt).await;
    let mut frames = open(&thread, Some("gone"));
    assert_eq!(view(&mut frames).await.earlier, EarlierTurns::Loading);
    let read = loaded(&mut frames).await;
    assert_eq!(
        (read.snapshot.transcript.len(), read.earlier),
        (17, EarlierTurns::Full)
    );
    thread.linked_thread_earlier("studio", "there").unwrap();
    let full = LinkedThreadFrame::Earlier(EarlierTurns::Full);
    assert_eq!(next(&mut frames).await, full);
    assert_eq!(fake.payloads(HISTORY).len(), 16);

    let many = |at: u64| -> Vec<Value> {
        (0..1_500)
            .map(|n| asked(&format!("p{at}-{n}"), 1, "Go"))
            .collect()
    };
    let large = |at: u64| vec![asked(&format!("p{at}"), 1, &"x".repeat(MIB))];
    for ((_fake, thread), kept, items) in [
        (long(prompt).await, 16, 17),
        (long(many).await, 2, 3_001),
        (long(large).await, 7, 8),
    ] {
        let mut frames = open(&thread, None);
        let mut read = view(&mut frames).await;
        let mut presses = 0;
        while read.earlier == EarlierTurns::More {
            assert!(presses <= kept, "{kept} pages are the most");
            read = earlier(&thread, &mut frames).await;
            presses += 1;
        }
        assert_eq!(
            (read.snapshot.transcript.len(), read.earlier),
            (items, EarlierTurns::Full)
        );
    }
}

fn grown(at: u64) -> Value {
    let text = format!("{at}{}", "x".repeat(MIB));
    said(&format!("n{at}"), 10_000 + at, &text)
}

fn command(id: &str, ordinal: u64) -> Value {
    json!({"id": id, "threadId": "there", "runId": "r", "type": "command_execution",
        "status": "running", "ordinal": ordinal, "input": "make", "output": ""})
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_that_grows_past_what_the_host_keeps_loses_its_oldest_turns_in_every_view() {
    let approval = json!({"id": "ask", "threadId": "there", "runId": "r", "type": "approval_request",
        "status": "running", "ordinal": 9_000, "requestId": "q", "requestKind": "command",
        "prompt": "Run it?"});
    let (fake, thread) = parent(move |tag, _, id| {
        (tag == LINKED).then(|| {
            let items = vec![approval.clone(), command("make", 9_001)];
            let mut first = window(5, items, None);
            first["projection"]["runtimeRequests"] = json!([{"id": "q", "status": "pending"}]);
            vec![chunk(id, vec![first])]
        })
    })
    .await;
    let mut frames = open(&thread, None);
    let first = view(&mut frames).await;
    let mut shown = Shown::default();
    shown.take(LinkedThreadFrame::View(Box::new(first.clone())));
    assert_eq!(first.snapshot.requests.len(), 1);
    let make = first.snapshot.transcript.last().unwrap().id;
    for at in 0..10 {
        fake.push(LINKED, vec![event(6 + at, "turn-item.updated", grown(at))]);
    }
    let mut ended = command("make", 9_001);
    ended["status"] = json!("completed");
    fake.push(LINKED, vec![event(16, "turn-item.updated", ended)]);
    reaches(&fake, &mut frames, &mut shown, 17).await;
    assert!(
        thread
            .linked_command_output("studio", "there", make)
            .await
            .is_err()
    );

    let late = view(&mut open(&thread, None)).await;
    let mut fresh = Shown::default();
    fresh.take(LinkedThreadFrame::View(Box::new(late.clone())));
    assert_eq!(shown, fresh);
    assert!(late.snapshot.transcript.iter().all(|item| item.id != make));
    assert_eq!(late.snapshot.requests.len(), 1);
    assert_eq!(late.earlier, EarlierTurns::Full);
    let texts = texts(&late);
    assert!(texts.iter().map(|text| text.len()).sum::<usize>() < 8 * MIB);
    let kept: Vec<u64> = texts
        .iter()
        .filter_map(|text| text.split('x').next()?.parse().ok())
        .collect();
    assert!((4..8).contains(&kept.len()), "{kept:?}");
    let newest: Vec<u64> = (10 - kept.len() as u64..10).collect();
    assert_eq!(kept, newest);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_step_started_before_the_window_takes_its_place_in_every_view() {
    let (fake, thread) = parent(|tag, _, id| {
        (tag == LINKED).then(|| {
            let items = vec![said("c", 7, "three"), said("d", 8, "four")];
            vec![chunk(id, vec![window(5, items, Some("c"))])]
        })
    })
    .await;
    let mut frames = open(&thread, None);
    view(&mut frames).await;
    fake.push(
        LINKED,
        vec![event(6, "turn-item.updated", said("b", 2, "two"))],
    );
    let shown = view(&mut frames).await;
    assert_eq!(texts(&shown), ["two", "three", "four"]);
    assert_eq!(view(&mut open(&thread, None)).await, shown);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_viewer_that_does_not_read_is_kept_little_for_and_then_shows_the_current_state() {
    let (fake, thread) = parent(|tag, _, id| {
        (tag == LINKED).then(|| vec![chunk(id, vec![window(5, vec![said("a", 1, "Hi")], None)])])
    })
    .await;
    let (mut slow, mut quick) = (open(&thread, None), open(&thread, None));
    view(&mut slow).await;
    view(&mut quick).await;
    let title = |at: u64| format!("{at}{}", "x".repeat(MIB));
    for at in 6..26 {
        let renamed = json!({"id": "there", "title": title(at)});
        fake.push(LINKED, vec![event(at, "thread.updated", renamed)]);
        told(&mut quick, LinkedThreadFrame::Title(title(at))).await;
    }
    let (mut shown, mut read) = (Shown::default(), 0);
    while shown.title != title(25) {
        let frame = next(&mut slow).await;
        read += serde_json::to_vec(&frame).unwrap().len();
        shown.take(frame);
    }
    assert!(read < 10 * MIB, "{read} bytes waited");
    assert_eq!(shown.transcript.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_with_more_than_fits_that_must_stay_ends_the_read_and_says_so() {
    const KEPT: usize = MIB / 4;
    let one = vec![event(
        6,
        "turn-item.updated",
        said("huge", 9, &"x".repeat(KEPT + 1)),
    )];
    let many = (0..9)
        .map(|at| {
            let files = json!([{"path": "x".repeat(KEPT / 8)}]);
            let checkpoint = json!({"id": format!("k{at}"), "runId": "r", "files": files});
            event(6 + at, "checkpoint.captured", checkpoint)
        })
        .collect::<Vec<_>>();
    for updates in [one, many] {
        let (fake, thread) = parent(|tag, _, id| {
            (tag == LINKED)
                .then(|| vec![chunk(id, vec![window(5, vec![said("a", 1, "Hi")], None)])])
        })
        .await;
        let mut frames = open_keeping(KEPT, &thread, None);
        view(&mut frames).await;
        let request = fake.request_id(LINKED);
        for update in updates {
            fake.push(LINKED, vec![update]);
        }
        let failure = find(&mut frames, "the end of the read", |frame| match frame {
            LinkedThreadFrame::Failure(failure) => failure,
            _ => None,
        })
        .await;
        assert_eq!(failure.problem, LinkedThreadProblem::TooLarge);
        fake.interrupted(&request).await;
        assert!(thread.linked_thread_earlier("studio", "there").is_ok());

        let mut again = open_keeping(KEPT, &thread, None);
        let ended = [
            LinkedThreadFrame::Earlier(EarlierTurns::Full),
            LinkedThreadFrame::Failure(Some(failure)),
        ];
        assert_eq!([next(&mut again).await, next(&mut again).await], ended);
        let read = view(&mut again).await;
        assert_eq!(texts(&read), ["Hi"]);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reader_that_ended_is_replaced_while_an_old_view_of_it_is_open() {
    let (fake, thread) = parent(|tag, _, id| {
        (tag == LINKED).then(|| vec![chunk(id, vec![window(5, vec![said("a", 1, "Hi")], None)])])
    })
    .await;
    let mut old = open(&thread, None);
    view(&mut old).await;
    fake.close();
    within("the end of the view", async {
        while old.recv().await.is_some() {}
    })
    .await;
    assert!(thread.linked_thread_earlier("studio", "there").is_err());
    let mut again = open(&thread, None);
    let LinkedThreadFrame::Failure(Some(failure)) = next(&mut again).await else {
        panic!("a new reader asks and tells what went wrong")
    };
    assert_eq!(failure.problem, LinkedThreadProblem::Unreachable);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_commands_output_is_read_in_full_from_the_linked_host() {
    let command = json!({"id": "c", "threadId": "before", "runId": "r", "type": "command_execution",
        "status": "completed", "ordinal": 1, "input": "ls", "outputOmitted": true});
    let listed = command.clone();
    let (fake, thread) = parent(move |tag, _, id| match tag {
        LINKED => Some(vec![chunk(
            id,
            vec![window(5, vec![listed.clone(), said("a", 2, "Hi")], None)],
        )]),
        ITEM => {
            let mut item = command.clone();
            item["output"] = json!("a.txt\n");
            Some(vec![ok(id, json!({"item": item}))])
        }
        _ => None,
    })
    .await;
    let mut frames = open(&thread, None);
    let read = view(&mut frames).await;
    let [listed, reply] = &read.snapshot.transcript[..] else {
        panic!("{read:?}")
    };
    let output = thread
        .linked_command_output("studio", "there", listed.id)
        .await
        .unwrap();
    assert_eq!(
        (output.kind, output.text.as_str(), output.running),
        (CommandOutputKind::Replace, "a.txt\n", false)
    );
    assert_eq!(
        fake.payloads(ITEM),
        [json!({"environmentId": "studio", "threadId": "before", "itemId": "c"})]
    );
    for item in [reply.id, ItemId(99)] {
        assert!(
            thread
                .linked_command_output("studio", "there", item)
                .await
                .is_err()
        );
    }
}
