use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use reqwest::redirect::Policy;
use reqwest::{Client, Response, StatusCode, Url};
use serde_json::value::RawValue;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio::task::JoinSet;

use super::{Ending, Link, Said, TOO_LARGE};
use crate::util::{TIMEOUT, lock};

const SESSION: HeaderName = HeaderName::from_static("mcp-session-id");
const VERSION: HeaderName = HeaderName::from_static("mcp-protocol-version");
const ACCEPTED: HeaderValue = HeaderValue::from_static("application/json, text/event-stream");
const EVENTS: HeaderValue = HeaderValue::from_static("text/event-stream");
const JSON: HeaderValue = HeaderValue::from_static("application/json");
const AGAIN: Duration = Duration::from_secs(3);
const GOODBYE: Duration = Duration::from_secs(2);
const REDIRECTS: usize = 5;

#[derive(Default)]
struct State {
    begin: Option<Value>,
    session: Option<HeaderValue>,
    version: Option<HeaderValue>,
}

struct Remote {
    client: Client,
    named: bool,
    url: Url,
    state: Mutex<State>,
    heard: mpsc::Sender<Said>,
}

enum Failure {
    SignIn,
    Gone,
    Other(String),
}

pub(super) struct Session {
    remote: Arc<Remote>,
    work: tokio::task::JoinHandle<()>,
}

pub(super) fn start(url: &str, headers: Vec<(String, String)>) -> Result<Link, String> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let url = Url::parse(url).map_err(|error| format!("The MCP server's URL: {error}"))?;
    let (mut sent, named) = (HeaderMap::new(), !headers.is_empty());
    for (name, value) in headers {
        let refused = |_| format!("The value for the header {name} cannot be sent.");
        let mut value = HeaderValue::from_str(&value).map_err(refused)?;
        value.set_sensitive(true);
        let known = HeaderName::from_bytes(name.as_bytes());
        sent.insert(known.map_err(|_| format!("{name:?} is no header."))?, value);
    }
    let home = url.origin();
    let near = Policy::custom(move |next| {
        if next.previous().len() > REDIRECTS || next.url().origin() != home {
            next.stop()
        } else {
            next.follow()
        }
    });
    let client = Client::builder()
        .default_headers(sent)
        .redirect(near)
        .connect_timeout(TIMEOUT)
        .build()
        .map_err(|error| format!("Could not set up the connection: {error}"))?;
    let (to, messages) = mpsc::unbounded_channel();
    let (heard, from) = mpsc::channel(64);
    let remote = Arc::new(Remote {
        client,
        named,
        url,
        state: Mutex::default(),
        heard,
    });
    let work = tokio::spawn(deliver(remote.clone(), messages));
    let end = Ending::Url(Session { remote, work });
    Ok(Link { to, from, end })
}

async fn deliver(remote: Arc<Remote>, mut messages: mpsc::UnboundedReceiver<Value>) {
    let mut tasks = JoinSet::new();
    while let Some(message) = messages.recv().await {
        while tasks.try_join_next().is_some() {}
        if message["method"] == "initialize" {
            *lock(&remote.state) = State {
                begin: Some(message.clone()),
                ..State::default()
            };
        }
        let begun = message["method"] == "notifications/initialized";
        if message.get("id").is_some() && message.get("method").is_some() {
            let remote = remote.clone();
            tasks.spawn(async move { remote.exchange(message).await });
            continue;
        }
        let _ = tokio::time::timeout(TIMEOUT, remote.exchange(message)).await;
        if begun {
            let remote = remote.clone();
            tasks.spawn(async move { remote.listen().await });
        }
    }
    std::future::pending().await
}

impl Remote {
    async fn exchange(&self, message: Value) {
        let mut sent = self.post(&message).await;
        if matches!(sent, Err(Failure::Gone)) {
            sent = match self.begin_again().await {
                Ok(()) => self.post(&message).await,
                Err(failure) => Err(failure),
            };
        }
        let id = message
            .get("id")
            .filter(|_| message.get("method").is_some());
        let said = match sent {
            Ok(()) => return,
            Err(Failure::SignIn) => Said::SignIn(id.cloned()),
            Err(failure) => {
                let Some(id) = id else { return };
                let reason = match failure {
                    Failure::Other(reason) => reason,
                    _ => "The MCP server ended the session.".to_owned(),
                };
                let error = json!({"code": -32000, "message": reason});
                Said::Message(json!({"jsonrpc": "2.0", "id": id, "error": error}).to_string())
            }
        };
        let _ = self.heard.send(said).await;
    }

    async fn begin_again(&self) -> Result<(), Failure> {
        let begin = {
            let mut state = lock(&self.state);
            (state.session, state.version) = (None, None);
            state.begin.clone().ok_or(Failure::Gone)?
        };
        let response = self.send(&begin).await?;
        self.keep_session(&response);
        self.read(response, &begin, false).await?;
        let begun = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        self.send(&begun).await.map(drop)
    }

    async fn post(&self, message: &Value) -> Result<(), Failure> {
        let response = self.send(message).await?;
        if message["method"] == "initialize" {
            self.keep_session(&response);
        }
        self.read(response, message, true).await
    }

    fn keep_session(&self, response: &Response) {
        lock(&self.state).session = response.headers().get(SESSION).cloned();
    }

    fn names(&self) -> HeaderMap {
        let state = lock(&self.state);
        let session = state.session.clone().map(|session| (SESSION, session));
        let version = state.version.clone().map(|version| (VERSION, version));
        session.into_iter().chain(version).collect()
    }

    async fn send(&self, message: &Value) -> Result<Response, Failure> {
        let names = self.names();
        let has_session = names.contains_key(SESSION);
        let response = self
            .client
            .post(self.url.clone())
            .headers(names)
            .header(ACCEPT, ACCEPTED)
            .header(CONTENT_TYPE, JSON)
            .body(message.to_string())
            .send()
            .await
            .map_err(unreachable)?;
        match response.status() {
            status if status.is_success() => Ok(response),
            StatusCode::UNAUTHORIZED if self.named => Err(Failure::Other(
                "The MCP server refused the value of its header.".to_owned(),
            )),
            StatusCode::UNAUTHORIZED => Err(Failure::SignIn),
            StatusCode::NOT_FOUND if has_session => Err(Failure::Gone),
            status => Err(Failure::Other(format!("The MCP server answered {status}."))),
        }
    }

    async fn read(&self, mut response: Response, asked: &Value, pass: bool) -> Result<(), Failure> {
        let mut events = Events::of(&response);
        let id = asked.get("id").filter(|_| asked.get("method").is_some());
        let mut answered = id.is_none();
        while let Some(chunk) = response.chunk().await.map_err(unreachable)? {
            for text in events.take(&chunk)? {
                answered |= self.hear(text, id, asked, pass).await;
            }
        }
        if let Some(text) = events.rest() {
            answered |= self.hear(text, id, asked, pass).await;
        }
        if answered {
            Ok(())
        } else {
            Err(Failure::Other(
                "The MCP server ended without an answer.".to_owned(),
            ))
        }
    }

    async fn hear(&self, text: String, id: Option<&Value>, asked: &Value, pass: bool) -> bool {
        let mut answered = false;
        for message in each_message(&text) {
            let read: Value = serde_json::from_str(&message).unwrap_or_default();
            let answers = id.is_some() && read.get("id") == id && read.get("method").is_none();
            answered |= answers;
            if answers && asked["method"] == "initialize" {
                let version = read["result"]["protocolVersion"].as_str();
                let version = version.and_then(|version| HeaderValue::from_str(version).ok());
                lock(&self.state).version = version;
            }
            if pass || !answers {
                let _ = self.heard.send(Said::Message(message)).await;
            }
        }
        answered
    }

    async fn listen(&self) {
        loop {
            let request = self.client.get(self.url.clone()).headers(self.names());
            let Ok(mut response) = request.header(ACCEPT, EVENTS).send().await else {
                return;
            };
            let mut events = Events::of(&response);
            if response.status() != StatusCode::OK || !events.streamed {
                return;
            }
            while let Ok(Some(chunk)) = response.chunk().await {
                let Ok(texts) = events.take(&chunk) else {
                    return;
                };
                for text in texts {
                    self.hear(text, None, &Value::Null, true).await;
                }
            }
            tokio::time::sleep(AGAIN).await;
        }
    }
}

fn unreachable(error: reqwest::Error) -> Failure {
    let error = error.without_url();
    Failure::Other(format!("Could not reach the MCP server: {error}"))
}

pub(super) fn each_message(text: &str) -> Vec<String> {
    if !text.trim_start().starts_with('[') {
        return vec![text.to_owned()];
    }
    let batch: Vec<Box<RawValue>> = serde_json::from_str(text).unwrap_or_default();
    batch
        .iter()
        .map(|message| message.get().to_owned())
        .collect()
}

struct Events {
    streamed: bool,
    bytes: Vec<u8>,
    data: String,
}

impl Events {
    fn of(response: &Response) -> Self {
        let kind = response.headers().get(CONTENT_TYPE);
        let kind = kind.and_then(|kind| kind.to_str().ok()).unwrap_or_default();
        Self {
            streamed: kind.to_ascii_lowercase().starts_with("text/event-stream"),
            bytes: Vec::new(),
            data: String::new(),
        }
    }

    fn take(&mut self, chunk: &[u8]) -> Result<Vec<String>, Failure> {
        let held = self.bytes.len() + self.data.len() + chunk.len();
        if held > crate::api::MAX_MESSAGE_BYTES {
            return Err(Failure::Other(TOO_LARGE.to_owned()));
        }
        let searched = self.bytes.len();
        self.bytes.extend_from_slice(chunk);
        let mut texts = Vec::new();
        if !self.streamed || !self.bytes[searched..].contains(&b'\n') {
            return Ok(texts);
        }
        let end = self.bytes.iter().rposition(|byte| *byte == b'\n');
        let rest = self.bytes.split_off(end.map_or(0, |end| end + 1));
        let lines = std::mem::replace(&mut self.bytes, rest);
        for line in String::from_utf8_lossy(&lines).lines() {
            if line.is_empty() {
                texts.extend(self.event());
            } else if let Some(data) = line.strip_prefix("data:") {
                if !self.data.is_empty() {
                    self.data.push('\n');
                }
                self.data.push_str(data.strip_prefix(' ').unwrap_or(data));
            }
        }
        Ok(texts)
    }

    fn event(&mut self) -> Option<String> {
        let data = std::mem::take(&mut self.data);
        (!data.trim().is_empty()).then_some(data)
    }

    fn rest(mut self) -> Option<String> {
        if self.streamed {
            return self.event();
        }
        let text = String::from_utf8_lossy(&self.bytes).into_owned();
        (!text.trim().is_empty()).then_some(text)
    }
}

impl Session {
    pub(super) async fn end(self) {
        self.work.abort();
        let names = self.remote.names();
        if names.contains_key(SESSION) {
            let goodbye = self.remote.client.delete(self.remote.url.clone());
            let _ = goodbye.headers(names).timeout(GOODBYE).send().await;
        }
    }
}
