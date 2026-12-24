use std::time::Duration;

use serde_json::{Value, json};

use super::Shared;
use crate::config::{HostValues, ServerTools, ToolChoice, server_tools};
use crate::relay::{Server, look};
use crate::store::Store;
use crate::t3::{Client, Failure};
use crate::thread_sets::{self, Binding};
use crate::util::TIMEOUT;
use crate::{McpServer, ValueKind};

pub(super) const PARENTS: usize = 16;

const REPEATS: &str = "its reason repeats a stored value.";

static LOOKING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub(super) async fn choice(
    shared: &Shared,
    server: &str,
    thread: &str,
) -> Result<Option<ToolChoice>, String> {
    let (mut offered, mut bound) = shared.store.offered_to(thread)?;
    if bound.is_none()
        && inherited(&shared.host.client, &shared.store, thread, TIMEOUT)
            .await?
            .is_some()
    {
        shared.thread_sets.wake();
        (offered, bound) = shared.store.offered_to(thread)?;
    }
    Ok(bound.and_then(|bound| offered.choice(&bound, server)))
}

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

pub(super) async fn look_up(shared: &Shared, name: &str) -> Result<ServerTools, String> {
    let _alone = LOOKING.lock().await;
    let catalog = shared.store.catalog()?;
    let server = catalog.blocks.mcp_servers.get(name);
    let server = server.ok_or_else(|| format!("There is no MCP server {name} on this host."))?;
    let given = server_tools::given(name, server, &catalog.values);
    let server = filled(name, server, &catalog.values)?;
    let seen = look::tools(server).await.map_err(|reason| {
        let hidden = catalog.values.repeated_in(&reason);
        let reason = if hidden { REPEATS } else { &reason };
        format!("Couldn't look up the tools of {name}: {reason}")
    })?;
    saw(shared, name, &given, seen).await
}

pub(super) async fn saw(
    shared: &Shared,
    name: &str,
    given: &str,
    seen: ServerTools,
) -> Result<ServerTools, String> {
    let seen = shared.store.saw_tools(name, given, seen)?;
    if !shared.store.catalog()?.is_placed(name) {
        shared.push_tools().await;
        shared.settle_threads().await;
    }
    Ok(seen)
}

pub(crate) fn filled(
    name: &str,
    server: &McpServer,
    values: &HostValues,
) -> Result<Server, String> {
    let named = |kind, keys: &std::collections::BTreeSet<String>| -> Vec<(String, String)> {
        let held = keys
            .iter()
            .filter_map(|key| Some((key, values.get(name, kind, key)?)));
        held.map(|(key, value)| (key.clone(), value.to_owned()))
            .collect()
    };
    let (server, given) = match server {
        McpServer::Command { command, args, env } => {
            let env = named(ValueKind::Env, env);
            let given = json!([command, args, env]);
            let (command, args) = (command.trim().to_owned(), args.clone());
            (Server::Command { command, args, env }, given)
        }
        McpServer::Url { url, headers } => {
            let headers = named(ValueKind::Header, headers);
            let given = json!([url, headers]);
            let url = url.trim().to_owned();
            (Server::Url { url, headers }, given)
        }
    };
    if given.to_string().contains("${") {
        return Err(format!(
            "{name} uses a variable that T3 fills in when a thread starts. Its tools show here \
             once a thread with a limited set used it."
        ));
    }
    Ok(server)
}
