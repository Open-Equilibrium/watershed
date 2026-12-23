use serde_json::{Value, json};

use super::thread::{SUBSCRIBE, command, event, follow, projection, run, until_sequence};
use crate::Thread;
use crate::event::AgentEvent;
use crate::thread::{QueuedMessage, QueuedSource, TurnStatus};

fn waiting(id: &str, ordinal: u64, position: Option<u64>) -> Value {
    let mut run = run(id, ordinal, "queued", &format!("m-{id}"));
    run["startedAt"] = Value::Null;
    run["queuePosition"] = json!(position);
    run
}

fn order(thread: &Thread) -> Vec<u64> {
    let turns = thread.snapshot().turns;
    turns.iter().map(|turn| turn.number).collect()
}

fn queued(thread: &Thread, number: u64) -> QueuedMessage {
    let turns = thread.snapshot().turns;
    let turn = turns.into_iter().find(|turn| turn.number == number);
    turn.and_then(|turn| turn.queued)
        .expect("the turn is queued")
}

#[tokio::test(flavor = "multi_thread")]
async fn queued_messages_say_their_files_and_who_sent_them() {
    let image = json!({"type": "image", "id": "att-1", "name": "shot.png",
        "mimeType": "image/png", "sizeBytes": 12});
    let (_fake, thread) = follow(
        projection(json!({
            "runs": [
                run("r1", 1, "running", "m-r1"),
                waiting("r2", 2, None),
                waiting("r3", 3, None),
                waiting("r4", 4, None),
                waiting("r5", 5, None),
                waiting("r6", 6, None),
                waiting("r7", 7, None),
                waiting("r8", 8, None),
            ],
            "messages": [
                {"id": "m-r1", "text": "go", "attachments": [image]},
                {"id": "m-r2", "text": "look", "createdBy": "user", "attachments": [image],
                 "context": {"version": 1, "records": [
                    {"kind": "image", "contextId": "i", "attachmentId": "att-1"},
                    {"kind": "response", "contextId": "a"}]}},
                {"id": "m-r3", "text": "[note](t3-context://v1/review-comment/c)", "attachments": [],
                 "context": {"version": 1, "records": [{"kind": "review-comment", "contextId": "c"}]}},
                {"id": "m-r4", "text": "daily", "createdBy": "agent", "scheduledTaskId": "task-1"},
                {"id": "m-r5", "text": "hi", "createdBy": "agent", "creationSource": "mcp",
                 "senderThreadId": "thread-2"},
                {"id": "m-r6", "text": "hi", "createdBy": "agent", "creationSource": "mcp",
                 "senderThreadId": "thread-3", "linkedSender":
                    {"environmentId": "other", "threadId": "thread-3", "title": "Far away"}},
                {"id": "m-r7", "text": "resume", "createdBy": "agent", "creationSource": "server"},
                {"id": "m-r8", "text": "done", "createdBy": "agent", "creationSource": "server",
                 "delegatedCompletion": {"parentRunId": "r1", "generation": 1, "taskIds": []}},
            ],
        })),
        1,
    )
    .await;
    assert_eq!(thread.snapshot().turns[0].queued, None);

    let first = queued(&thread, 2);
    assert_eq!(first.files.len(), 1);
    assert_eq!(first.files[0].name, "shot.png");
    assert_eq!(first.source, QueuedSource::User);
    assert!(!first.has_context);
    assert!(queued(&thread, 3).has_context);
    assert_eq!(
        queued(&thread, 4).source,
        QueuedSource::Routine {
            task: "task-1".to_owned()
        }
    );
    let agent =
        |thread: &str, environment: Option<&str>, title: Option<&str>| QueuedSource::Agent {
            thread: Some(thread.to_owned()),
            environment: environment.map(str::to_owned),
            title: title.map(str::to_owned),
        };
    assert_eq!(queued(&thread, 5).source, agent("thread-2", None, None));
    assert_eq!(
        queued(&thread, 6).source,
        agent("thread-3", Some("other"), Some("Far away"))
    );
    assert_eq!(queued(&thread, 7).source, QueuedSource::Host);
    assert_eq!(queued(&thread, 8).source, QueuedSource::Completion);
}

#[tokio::test(flavor = "multi_thread")]
async fn queued_messages_come_in_the_order_they_will_run_and_can_be_moved() {
    let (fake, thread) = follow(
        projection(json!({
            "runs": [
                run("r1", 1, "running", "m-r1"),
                waiting("r2", 2, Some(3)),
                waiting("r3", 3, Some(1)),
                waiting("r4", 4, None),
            ],
            "messages": [
                {"id": "m-r2", "text": "two"},
                {"id": "m-r3", "text": "three"},
                {"id": "m-r4", "text": "four"},
            ],
        })),
        1,
    )
    .await;
    assert_eq!(order(&thread), [1, 3, 2, 4]);

    thread.move_queued(2, Some(3)).await.unwrap();
    assert_eq!(
        command(&fake),
        json!({"type": "queued-run.reorder", "threadId": "thread-1",
            "runId": "r2", "beforeRunId": "r3"})
    );
    thread.move_queued(3, None).await.unwrap();
    assert_eq!(
        command(&fake),
        json!({"type": "queued-run.reorder", "threadId": "thread-1",
            "runId": "r3", "beforeRunId": null})
    );
    let gone = thread.move_queued(4, Some(1)).await.unwrap_err();
    assert_eq!(gone, "Turn 1 is not queued.");

    let (_, mut events) = thread.subscribe();
    fake.push(
        SUBSCRIBE,
        vec![event(2, "run.updated", waiting("r2", 2, Some(1)))],
    );
    let told = until_sequence(&fake, &mut events, 3).await;
    assert_eq!(
        told,
        [AgentEvent::TurnsChanged {
            turns: Vec::new(),
            order: Some(vec![1, 2, 3, 4])
        }]
    );
    assert_eq!(order(&thread), [1, 2, 3, 4]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_queued_message_that_loses_a_file_tells_its_turns_changed() {
    let message = |files: Value| json!({"id": "m-r1", "text": "look", "attachments": files});
    let (fake, thread) = follow(
        projection(json!({
            "runs": [waiting("r1", 1, None)],
            "messages": [message(json!([{"type": "file", "id": "a", "name": "a.txt"}]))],
        })),
        1,
    )
    .await;
    let (_, mut events) = thread.subscribe();
    fake.push(
        SUBSCRIBE,
        vec![event(2, "message.updated", message(json!([])))],
    );
    let told = until_sequence(&fake, &mut events, 3).await;
    let turns = thread.turns();
    assert_eq!(told, [AgentEvent::TurnsChanged { turns, order: None }]);
    assert!(queued(&thread, 1).files.is_empty());
    assert_eq!(thread.snapshot().turns[0].status, TurnStatus::Queued);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_queued_message_is_listed_only_once_its_text_is_known_and_holds_the_thread_from_the_start()
 {
    let (fake, thread) = follow(
        projection(json!({
            "runs": [run("r1", 1, "completed", "m-r1")],
            "messages": [{"id": "m-r1", "text": "go"}],
        })),
        1,
    )
    .await;
    assert!(thread.idle());
    let (_, mut events) = thread.subscribe();
    fake.push(
        SUBSCRIBE,
        vec![event(2, "run.created", waiting("r2", 2, None))],
    );
    until_sequence(&fake, &mut events, 3).await;
    assert_eq!(order(&thread), [1]);
    assert!(!thread.idle());

    let message = json!({"id": "m-r2", "text": "next", "createdBy": "agent",
        "scheduledTaskId": "task-1"});
    fake.push(SUBSCRIBE, vec![event(4, "message.updated", message)]);
    let told = until_sequence(&fake, &mut events, 5).await;
    let shown = AgentEvent::TurnsChanged {
        turns: vec![thread.turns().remove(1)],
        order: None,
    };
    assert!(told.contains(&shown), "{told:?}");
    assert_eq!(order(&thread), [1, 2]);
    assert_eq!(thread.snapshot().turns[1].prompt, "next");
    let task = "task-1".to_owned();
    assert_eq!(queued(&thread, 2).source, QueuedSource::Routine { task });
}
