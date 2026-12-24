use serde_json::{Value, json};

use super::thread::{COMMAND, SUBSCRIBE, event, follow, projection, run, until_sequence};
use crate::{AgentEvent, Revertible};

pub(super) fn records(worktree: Value) -> Value {
    let kept = |turn: u64, status: &str| {
        let of_turn = |value: Value| if turn == 0 { Value::Null } else { value };
        json!({"id": format!("root-{turn}"), "scopeId": "root", "status": status, "files": [],
            "runId": of_turn(json!(format!("r{turn}"))), "appRunOrdinal": of_turn(json!(turn)),
            "ordinalWithinScope": turn})
    };
    let mut records = projection(json!({
        "runs": (1..=5).map(|n| run(&format!("r{n}"), n, "completed", &format!("m{n}")))
            .collect::<Vec<_>>(),
        "checkpointScopes": [{"id": "root", "cwd": "/w"}],
        "checkpoints": [kept(0, "missing"), kept(1, "ready"), kept(2, "error"), kept(3, "ready")],
    }));
    records["thread"]["worktreePath"] = worktree;
    records
}

#[tokio::test]
async fn a_turn_whose_files_were_not_kept_still_gives_back_the_chat_and_only_that_turn() {
    let (fake, thread) = follow(records(json!("/w")), 1).await;
    let offered: Vec<_> = thread.turns().iter().map(|turn| turn.revertible).collect();
    assert_eq!(
        offered,
        [
            Some(Revertible::Chat),
            Some(Revertible::Files),
            Some(Revertible::Chat),
            Some(Revertible::Files),
            Some(Revertible::No),
        ]
    );
    for turn in [1, 3] {
        let refused = thread.revert(turn, true).await.unwrap_err();
        assert!(refused.contains("files"), "{refused}");
    }
    for files in [true, false] {
        assert!(thread.revert(5, files).await.is_err());
    }
    assert!(fake.payloads(COMMAND).is_empty());
    for (turn, files, checkpoint) in [
        (1, false, "root-0"),
        (3, false, "root-2"),
        (4, true, "root-3"),
    ] {
        thread.revert(turn, files).await.unwrap();
        let sent = fake.payloads(COMMAND).pop().unwrap();
        assert_eq!(
            (&sent["checkpointId"], &sent["restoreFiles"]),
            (&json!(checkpoint), &json!(files))
        );
    }
}

#[tokio::test]
async fn files_are_offered_once_the_thread_has_a_worktree_of_its_own() {
    let shared = records(Value::Null);
    let mut own = shared["thread"].clone();
    own["worktreePath"] = json!("/w");
    let (fake, thread) = follow(shared, 1).await;
    let offered = || thread.turns()[1].revertible;
    assert_eq!(offered(), Some(Revertible::SharedFolder));
    let refused = thread.revert(2, true).await.unwrap_err();
    assert!(
        refused.contains("worktree of the thread's own"),
        "{refused}"
    );
    assert!(fake.payloads(COMMAND).is_empty());
    let (_, mut events) = thread.subscribe();
    fake.push(SUBSCRIBE, vec![event(2, "thread.updated", own)]);
    let seen = until_sequence(&fake, &mut events, 3).await;
    assert_eq!(offered(), Some(Revertible::Files));
    let told = seen.iter().any(|event| {
        matches!(event, AgentEvent::TurnsChanged { turns, .. }
            if turns.iter().map(|turn| turn.number).eq([1, 2, 3, 4]))
    });
    assert!(told, "{seen:?}");
}

#[tokio::test]
async fn a_message_withdrawn_from_the_queue_does_not_stand_before_the_next_turn() {
    let mut records = records(json!("/w"));
    for (run, status) in [(1, "cancelled"), (3, "queued")] {
        records["runs"][run]["status"] = json!(status);
        records["runs"][run]["startedAt"] = Value::Null;
    }
    records["checkpoints"].as_array_mut().unwrap().remove(2);
    let (fake, thread) = follow(records, 1).await;
    let turn = |number| {
        let turns = thread.turns();
        turns
            .into_iter()
            .find(|turn| turn.number == number)
            .unwrap()
    };
    for (number, checkpoint) in [(3, "root-1"), (5, "root-3")] {
        assert_eq!(turn(number).revertible, Some(Revertible::Files), "{number}");
        thread.revert(number, true).await.unwrap();
        let sent = fake.payloads(COMMAND).pop().unwrap();
        assert_eq!(sent["checkpointId"], checkpoint);
    }
}
