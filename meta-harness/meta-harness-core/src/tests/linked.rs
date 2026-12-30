use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::{Value, json};

use super::fake_t3::{Fake, chunk, fail, ok};
use super::linked_model::Shown;
use super::thread::{SUBSCRIBE, attach, event, projection, run};
use super::within;
use crate::event::AgentEvent;
use crate::thread::Thread;
use crate::thread::linked::{LIMITS, Limits, LinkedThreadFrames};
use crate::{EarlierTurns, LinkedThreadFrame, LinkedThreadProblem, LinkedThreadView};

pub(super) const LINKED: &str = "peerLinks.subscribeThread";
pub(super) const HISTORY: &str = "peerLinks.threadHistoryPage";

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

const MIB: usize = 1024 * 1024;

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

fn refused(id: &str, reason: &str) -> tokio_tungstenite::tungstenite::Message {
    let error = json!({"_tag": "PeerLinkThreadReadError", "reason": reason, "label": "Studio",
        "message": "Refused."});
    fail(id, json!([{"_tag": "Fail", "error": error}]))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_that_stops_answering_is_asked_again_with_what_was_read() {
    let (fake, thread) = parent(|tag, _, id| {
        (tag == LINKED).then(|| {
            let mut first = window(5, vec![said("a", 1, "Hi")], None);
            first["snapshotHash"] = json!("h1");
            vec![chunk(id, vec![first]), refused(id, "unreachable")]
        })
    })
    .await;
    let _frames = open(&thread, None);
    fake.received(LINKED, 2).await;
    assert_eq!(fake.payloads(LINKED)[1]["ifSnapshotMatches"], "h1");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_expired_link_waits_for_the_person() {
    let (fake, thread) =
        parent(|tag, _, id| (tag == LINKED).then(|| vec![refused(id, "expired")])).await;
    let mut frames = open(&thread, None);
    next(&mut frames).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(fake.payloads(LINKED).len(), 1);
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
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_that_updates_leave_no_room_for_is_told_as_failed() {
    let (fake, _thread, mut frames, _) = waiting().await;
    let text = "x".repeat(MIB);
    for at in 0..9 {
        let item = settled(&format!("z{at}"), 3, &text);
        fake.push(LINKED, vec![event(6 + at, "turn-item.updated", item)]);
    }
    find(&mut frames, "the failed page", |frame| {
        (frame == LinkedThreadFrame::Earlier(EarlierTurns::Failed)).then_some(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_viewer_that_does_not_read_is_kept_little_for() {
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
        find(&mut quick, "the title", |frame| {
            (frame == LinkedThreadFrame::Title(title(at))).then_some(())
        })
        .await;
    }
    let (mut shown, mut read) = (Shown::default(), 0);
    while shown.title != title(25) {
        let frame = next(&mut slow).await;
        read += serde_json::to_vec(&frame).unwrap().len();
        shown.take(frame);
    }
    assert!(read < 10 * MIB, "{read} bytes waited");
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
    let mut again = open(&thread, None);
    next(&mut again).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_commands_output_is_asked_of_the_thread_its_step_belongs_to() {
    let (fake, thread) = parent(|tag, _, id| {
        (tag == LINKED).then(|| {
            let command = json!({"id": "c", "threadId": "before", "runId": "r",
                "type": "command_execution", "status": "completed", "ordinal": 1, "input": "ls",
                "outputOmitted": true});
            vec![chunk(id, vec![window(5, vec![command], None)])]
        })
    })
    .await;
    let mut frames = open(&thread, None);
    let listed = view(&mut frames).await.snapshot.transcript[0].id;
    let _ = thread
        .linked_command_output("studio", "there", listed)
        .await;
    assert_eq!(
        fake.payloads("peerLinks.threadItem")[0]["threadId"],
        "before"
    );
}
