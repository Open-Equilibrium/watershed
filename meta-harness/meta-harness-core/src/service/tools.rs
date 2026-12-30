use std::time::Duration;

use serde_json::{Value, json};

use crate::store::Store;
use crate::t3::{Client, Failure};
use crate::thread_sets::{self, Binding};
pub(super) const PARENTS: usize = 16;

pub(crate) async fn inherited(
    client: &Client,
    store: &Store,
    thread: &str,
    answer: Duration,
) -> Result<Option<Binding>, String> {
    let mut from = thread.to_owned();
    for _ in 0..PARENTS {
        let Maker::Thread(parent) = made_by(client, &from, answer).await? else {
            return Ok(None);
        };
        let db = store.db();
        if let Some(bound) = thread_sets::bound(&db, &parent)? {
            return thread_sets::inherit(&db, thread, &bound);
        }
        if let Some(limits) = thread_sets::earlier(&db, &parent)? {
            let new = thread_sets::copy_limits(&db, &parent, thread)?;
            return Ok(new.then_some(limits));
        }
        from = parent;
    }
    Ok(None)
}

#[derive(Debug, PartialEq)]
pub(crate) enum Maker {
    Thread(String),
    Person,
    Unknown,
}

pub(super) async fn made_by(
    client: &Client,
    thread: &str,
    answer: Duration,
) -> Result<Maker, String> {
    let asked = json!({"threadId": thread, "requestCompletionMarker": true});
    let read = async {
        let mut stream = client
            .stream("orchestration.subscribeThread", asked)
            .await?;
        while let Some(message) = stream.recv().await {
            if message["kind"] == "snapshot" {
                return Ok(maker(&message["projection"]));
            }
        }
        match stream.failure() {
            Some(Failure::ConnectionLost) => Err("T3 closed the connection.".to_owned()),
            Some(Failure::Refused(..)) | None => Ok(Maker::Unknown),
        }
    };
    tokio::time::timeout(answer, read)
        .await
        .map_err(|_| "T3 did not answer in time.".to_owned())?
}

pub(crate) fn maker(projection: &Value) -> Maker {
    let thread = &projection["thread"];
    if let Some(parent) = thread["lineage"]["parentThreadId"].as_str() {
        return Maker::Thread(parent.to_owned());
    }
    if !thread["linkOrigin"].is_null() {
        return Maker::Unknown;
    }
    let sender = || {
        let messages = projection["messages"].as_array()?.iter();
        let first = messages.min_by_key(|message| message["createdAt"].as_str())?;
        let made = thread["createdBy"] == "agent" && first["createdBy"] == "agent";
        first["senderThreadId"].as_str().filter(|_| made)
    };
    sender().map_or(Maker::Person, |sender| Maker::Thread(sender.to_owned()))
}
