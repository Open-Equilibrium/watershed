use std::time::Duration;

use serde_json::{Value, json};

use super::{Link, Said, Server, refused};
use crate::config::ServerTools;

const LOOK: Duration = Duration::from_secs(60);
const PAGES: usize = 64;
const VERSION: &str = "2025-06-18";

pub(crate) async fn tools(server: Server) -> Result<ServerTools, String> {
    let mut link = server.start(true)?;
    let asked = tokio::time::timeout(LOOK, ask(&mut link)).await;
    link.end(false).await;
    asked.map_err(|_| format!("It did not answer within {} seconds.", LOOK.as_secs()))?
}

async fn ask(link: &mut Link) -> Result<ServerTools, String> {
    let client = json!({"name": "meta-harness", "version": env!("CARGO_PKG_VERSION")});
    let hello = json!({"protocolVersion": VERSION, "capabilities": {}, "clientInfo": client});
    let Some(begun) = initialize(link, hello).await? else {
        return Ok(ServerTools::asking_to_sign_in());
    };
    let mut seen = ServerTools::default();
    if begun["capabilities"]["tools"].is_null() {
        return Ok(seen);
    }
    initialized(link)?;
    let mut params = json!({});
    for page in 1..=PAGES {
        let Some(result) = request(link, page, "tools/list", params).await? else {
            return Ok(ServerTools::asking_to_sign_in());
        };
        crate::host::each(&result["tools"]).for_each(|tool| seen.add(tool));
        match result["nextCursor"].as_str() {
            Some(cursor) => params = json!({"cursor": cursor}),
            None => return Ok(seen),
        }
    }
    Err(format!("It names more than {PAGES} pages of tools."))
}

pub(super) async fn initialize(link: &mut Link, hello: Value) -> Result<Option<Value>, String> {
    request(link, 0, "initialize", hello).await
}

pub(super) fn initialized(link: &Link) -> Result<(), String> {
    send(
        link,
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
    )
}

fn send(link: &Link, message: Value) -> Result<(), String> {
    link.to.send(message).map_err(|_| ENDED.to_owned())
}

const ENDED: &str = "It ended before it named its tools.";

async fn request(
    link: &mut Link,
    id: usize,
    method: &str,
    params: Value,
) -> Result<Option<Value>, String> {
    send(
        link,
        json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}),
    )?;
    loop {
        let text = match link.from.recv().await.ok_or(ENDED)? {
            Said::Message(text) => text,
            Said::SignIn(_) => return Ok(None),
        };
        let mut message: Value = serde_json::from_str(&text).unwrap_or_default();
        if let (Some(_), Some(asked)) = (message.get("method"), message.get("id")) {
            let mut answer = json!({"jsonrpc": "2.0", "id": asked});
            if message["method"] == "ping" {
                answer["result"] = json!({});
            } else {
                answer["error"] = json!({"code": -32601, "message": "Method not found"});
            }
            send(link, answer)?;
        } else if message["id"] == id && message.get("method").is_none() {
            return match refused(&message) {
                Some(reason) => Err(reason),
                None => Ok(Some(message["result"].take())),
            };
        }
    }
}
