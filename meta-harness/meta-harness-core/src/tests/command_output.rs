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
        "turnItems": [command("own", "thread-1")],
        "visibleTurnItems": [{"visibility": "inherited", "item": command("before", "parent")}],
    });
    let frame = |kind: &str, text: &str, running: bool| json!({"kind": kind, "text": text, "truncated": false, "running": running});
    let (fake, thread) = follow_answering(projection(records), 0, move |tag, payload, id| {
        match (tag, payload["itemId"].as_str()) {
            (OUTPUT, Some("own")) => vec![
                chunk(
                    id,
                    vec![
                        frame("replace", "a\n", true),
                        frame("append", "b", true),
                        frame("replace", "a\nb", false),
                    ],
                ),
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
    let [inherited, own] = commands[..] else {
        panic!("{commands:?}")
    };

    let mut output = thread.command_output(own).await.unwrap();
    let mut frames = Vec::new();
    while let Some(frame) = output.recv().await.unwrap() {
        frames.push(frame);
    }
    let of = |kind, text: &str, running| CommandOutputFrame {
        kind,
        text: text.to_owned(),
        truncated: false,
        running,
    };
    assert_eq!(
        frames,
        [
            of(CommandOutputKind::Replace, "a\n", true),
            of(CommandOutputKind::Append, "b", true),
            of(CommandOutputKind::Replace, "a\nb", false),
        ]
    );
    let mut refused = thread.command_output(inherited).await.unwrap();
    assert_eq!(refused.recv().await, Err("No such command.".to_owned()));
    assert!(thread.command_output(ItemId(99)).await.is_err());
    assert_eq!(
        fake.payloads(OUTPUT),
        [
            json!({"threadId": "thread-1", "itemId": "own"}),
            json!({"threadId": "parent", "itemId": "before"}),
        ]
    );
}
