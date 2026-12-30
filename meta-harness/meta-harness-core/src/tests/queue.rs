use serde_json::{Value, json};

use super::thread::{SUBSCRIBE, event, follow, projection, run, until_sequence};
use crate::Thread;
use crate::event::AgentEvent;
use crate::thread::{QueuedMessage, QueuedSource};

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

#[tokio::test(flavor = "multi_thread")]
async fn a_queued_message_of_the_host_says_so_shows_a_lost_file_and_moves_only_before_the_queued() {
    let message = |files: Value| {
        json!({"id": "m-r1", "text": "resume", "createdBy": "agent", "creationSource": "server",
            "attachments": files})
    };
    let (fake, thread) = follow(
        projection(json!({
            "runs": [waiting("r1", 1, None)],
            "messages": [message(json!([{"type": "file", "id": "a", "name": "a.txt"}]))],
        })),
        1,
    )
    .await;
    assert_eq!(queued(&thread, 1).source, QueuedSource::Host);
    assert!(thread.move_queued(1, Some(9)).await.is_err());

    let (_, mut events) = thread.subscribe();
    fake.push(
        SUBSCRIBE,
        vec![event(2, "message.updated", message(json!([])))],
    );
    let told = until_sequence(&fake, &mut events, 3).await;
    let turns = thread.turns();
    assert_eq!(told, [AgentEvent::TurnsChanged { turns, order: None }]);
}
