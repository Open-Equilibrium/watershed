use std::time::Duration;

use serde_json::{Value, json};

use super::fake_t3::{chunk, fail, ok};
use super::thread::{follow_answering, projection, run};
use crate::event::ItemKind;
use crate::{CommandOutputFrame, CommandOutputKind, ItemId};

const OUTPUT: &str = "orchestration.subscribeCommandOutput";

fn command(id: &str, thread: &str) -> Value {
    json!({"id": id, "threadId": thread, "runId": "r", "type": "command_execution",
        "status": "running", "input": "npm test"})
}

#[tokio::test(flavor = "multi_thread")]
async fn a_commands_output_streams_from_the_thread_the_command_ran_in() {
    let records = json!({
        "runs": [run("r", 1, "running", "m")],
        "turnItems": [command("own", "thread-1"), command("over", "thread-1")],
        "visibleTurnItems": [{"visibility": "inherited", "item": command("before", "parent")}],
    });
    let frame = |kind: &str, text: &str, running: bool| json!({"kind": kind, "text": text, "truncated": false, "running": running});
    let (fake, thread) = follow_answering(projection(records), 0, move |tag, payload, id| {
        match (tag, payload["itemId"].as_str()) {
            (OUTPUT, Some("own")) => vec![chunk(id, vec![frame("replace", "a\n", true)])],
            (OUTPUT, Some("over")) => vec![
                chunk(id, vec![frame("replace", "done", false)]),
                ok(id, Value::Null),
            ],
            (OUTPUT, _) => vec![fail(
                id,
                json!([{"_tag": "Fail", "error": {"message": "No such command."}}]),
            )],
            _ => vec![ok(id, json!({}))],
        }
    })
    .await;
    let commands: Vec<ItemId> = thread
        .snapshot()
        .transcript
        .iter()
        .filter(|item| item.kind == ItemKind::CommandExecution)
        .map(|item| item.id)
        .collect();
    let [inherited, own, over] = commands[..] else {
        panic!("{commands:?}")
    };

    let mut output = thread.command_output(own).await.unwrap();
    let of = |kind, text: &str, running| CommandOutputFrame {
        kind,
        text: text.to_owned(),
        truncated: false,
        running,
    };
    let first = tokio::time::timeout(Duration::from_secs(5), output.recv())
        .await
        .expect("the first output comes while the command runs");
    assert_eq!(first, Ok(Some(of(CommandOutputKind::Replace, "a\n", true))));
    fake.push(
        OUTPUT,
        vec![frame("append", "b", true), frame("replace", "a\nb", false)],
    );
    for next in [
        of(CommandOutputKind::Append, "b", true),
        of(CommandOutputKind::Replace, "a\nb", false),
    ] {
        assert_eq!(output.recv().await, Ok(Some(next)));
    }
    let mut ended = thread.command_output(over).await.unwrap();
    let done = of(CommandOutputKind::Replace, "done", false);
    assert_eq!(ended.recv().await, Ok(Some(done)));
    assert_eq!(ended.recv().await, Ok(None));
    let mut refused = thread.command_output(inherited).await.unwrap();
    assert_eq!(refused.recv().await, Err("No such command.".to_owned()));
    assert!(thread.command_output(ItemId(99)).await.is_err());
    assert_eq!(
        fake.payloads(OUTPUT),
        [
            json!({"threadId": "thread-1", "itemId": "own"}),
            json!({"threadId": "thread-1", "itemId": "over"}),
            json!({"threadId": "parent", "itemId": "before"}),
        ]
    );
}
