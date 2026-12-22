use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::fake_t3::{Fake, chunk, fail, ok};
use super::thread::{SUBSCRIBE, attach, event, projection, run};
use super::within;
use crate::event::AgentEvent;
use crate::thread::Thread;
use crate::thread::linked::LinkedThreadFrames;
use crate::{
    CommandOutputKind, EarlierTurns, ItemId, LinkedThreadFrame, LinkedThreadProblem,
    LinkedThreadView,
};

const LINKED: &str = "peerLinks.subscribeThread";
const HISTORY: &str = "peerLinks.threadHistoryPage";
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

fn row(visibility: &str, item: Value) -> Value {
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

async fn parent(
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
    thread
        .linked_thread_retrying(
            "studio",
            "there",
            through.map(str::to_owned),
            Duration::from_millis(50),
        )
        .unwrap()
}

async fn next(frames: &mut LinkedThreadFrames) -> LinkedThreadFrame {
    within("the next frame", frames.recv())
        .await
        .expect("the subagent is still read")
}

async fn view(frames: &mut LinkedThreadFrames) -> LinkedThreadView {
    loop {
        if let LinkedThreadFrame::View(view) = next(frames).await {
            return *view;
        }
    }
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
    let mut seen = Vec::new();
    while seen.last() != Some(&LinkedThreadFrame::Title("Looked".to_owned())) {
        seen.push(next(&mut frames).await);
    }
    assert!(seen.iter().any(|frame| matches!(
        frame,
        LinkedThreadFrame::Turns(turns) if turns[0].status == crate::TurnStatus::Completed
    )));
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
    while !matches!(next(&mut frames).await, LinkedThreadFrame::Failure(Some(_))) {}
    let mut late = open(&thread, None);
    assert_eq!(texts(&view(&mut late).await), ["Hi"]);
    offline.store(false, Ordering::SeqCst);
    while next(&mut frames).await != LinkedThreadFrame::Failure(None) {}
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
            vec![fail(id, json!([{"_tag": "Fail", "error": error}]))]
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
    let second = view(&mut frames).await;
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
    let failed = view(&mut frames).await;
    assert_eq!(failed.earlier, EarlierTurns::Failed);

    let (_other, thread) = parent(pages).await;
    let mut frames = open(&thread, Some("a"));
    assert_eq!(view(&mut frames).await.earlier, EarlierTurns::Loading);
    let whole = view(&mut frames).await;
    assert_eq!(texts(&whole), ["one", "two", "three", "four"]);
    assert_eq!(whole.earlier, EarlierTurns::None);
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
