use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use reqwest::redirect::Policy;
use reqwest::{Client, Response, StatusCode, Url};
use serde_json::value::RawValue;
use serde_json::{Value, json};
use tokio::sync::{Notify, mpsc};
use tokio::task::{AbortHandle, JoinSet};

use super::{Ending, Link, Said, TOO_LARGE, refused};
use crate::util::{TIMEOUT, lock};

const SESSION: HeaderName = HeaderName::from_static("mcp-session-id");
const VERSION: HeaderName = HeaderName::from_static("mcp-protocol-version");
const LAST_EVENT: HeaderName = HeaderName::from_static("last-event-id");
const ACCEPTED: HeaderValue = HeaderValue::from_static("application/json, text/event-stream");
const EVENTS: HeaderValue = HeaderValue::from_static("text/event-stream");
const JSON: HeaderValue = HeaderValue::from_static("application/json");
const AGAIN: Duration = Duration::from_secs(3);
const SOONEST: Duration = Duration::from_millis(100);
const LATEST: Duration = Duration::from_secs(60);
const RESUMES: u32 = 5;
const GOODBYE: Duration = Duration::from_secs(2);
const REDIRECTS: usize = 5;

#[derive(Default)]
struct State {
    begin: Option<Value>,
    session: Option<HeaderValue>,
    version: Option<HeaderValue>,
}

impl State {
    fn names(&self) -> HeaderMap {
        let session = self.session.clone().map(|session| (SESSION, session));
        let version = self.version.clone().map(|version| (VERSION, version));
        session.into_iter().chain(version).collect()
    }
}

struct Remote {
    client: Client,
    named: bool,
    url: Url,
    state: Mutex<State>,
    beginning: tokio::sync::Mutex<()>,
    begun: Notify,
    heard: mpsc::Sender<Said>,
}

enum Failure {
    SignIn,
    Gone(HeaderValue),
    Refused(StatusCode),
    Unreachable(String),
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
        beginning: tokio::sync::Mutex::default(),
        begun: Notify::new(),
        heard,
    });
    let work = tokio::spawn(deliver(remote.clone(), messages));
    let end = Ending::Url(Session { remote, work });
    Ok(Link { to, from, end })
}

async fn deliver(remote: Arc<Remote>, mut messages: mpsc::UnboundedReceiver<Value>) {
    let mut tasks = JoinSet::new();
    let mut asked: HashMap<String, AbortHandle> = HashMap::new();
    let mut listening: Option<AbortHandle> = None;
    while let Some(message) = messages.recv().await {
        while tasks.try_join_next().is_some() {}
        asked.retain(|_, task| !task.is_finished());
        if message["method"] == "initialize" {
            *lock(&remote.state) = State {
                begin: Some(message.clone()),
                ..State::default()
            };
        }
        let method = message["method"].as_str().unwrap_or_default().to_owned();
        if let Some(id) = message.get("id").filter(|_| !method.is_empty()) {
            let (id, remote) = (id.to_string(), remote.clone());
            asked.insert(
                id,
                tasks.spawn(async move { remote.exchange(message).await }),
            );
            continue;
        }
        let ended = (method == "notifications/cancelled")
            .then(|| asked.remove(&message["params"]["requestId"].to_string()));
        let _ = tokio::time::timeout(TIMEOUT, remote.exchange(message)).await;
        if let Some(task) = ended.flatten() {
            task.abort();
        }
        if method == "notifications/initialized" {
            let remote = remote.clone();
            let next = tasks.spawn(async move { remote.listen().await });
            if let Some(before) = listening.replace(next) {
                before.abort();
            }
        }
    }
}

impl Remote {
    async fn exchange(&self, message: Value) {
        let mut sent = self.post(&message).await;
        if let Err(Failure::Gone(session)) = &sent {
            sent = match self.begin_again(session).await {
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
                    Failure::Refused(status) => format!("The MCP server answered {status}."),
                    Failure::Unreachable(reason) | Failure::Other(reason) => reason,
                    _ => "The MCP server ended the session.".to_owned(),
                };
                let error = json!({"code": -32000, "message": reason});
                Said::Message(json!({"jsonrpc": "2.0", "id": id, "error": error}).to_string())
            }
        };
        let _ = self.heard.send(said).await;
    }

    async fn begin_again(&self, lost: &HeaderValue) -> Result<(), Failure> {
        let _alone = self.beginning.lock().await;
        let begin = {
            let state = lock(&self.state);
            if state.session.as_ref() != Some(lost) {
                return Ok(());
            }
            let begin = state.begin.clone();
            begin.ok_or_else(|| Failure::Gone(lost.clone()))?
        };
        let response = self.send(&begin, HeaderMap::new()).await?;
        let session = session_of(&response);
        let answer = self.read(response, &begin, false).await?;
        if !answer["result"].is_object() {
            let reason = refused(&answer).unwrap_or_else(|| "it gave no result".to_owned());
            let reason = format!("The MCP server began no new session: {reason}");
            return Err(Failure::Other(reason));
        }
        let names = State {
            begin: None,
            session: session.clone(),
            version: lock(&self.state).version.clone(),
        };
        let begun = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        self.send(&begun, names.names()).await?;
        lock(&self.state).session = session;
        self.begun.notify_one();
        Ok(())
    }

    async fn post(&self, message: &Value) -> Result<(), Failure> {
        let response = self.send(message, self.names()).await?;
        if message["method"] == "initialize" {
            lock(&self.state).session = session_of(&response);
        }
        self.read(response, message, true).await.map(drop)
    }

    fn names(&self) -> HeaderMap {
        lock(&self.state).names()
    }

    async fn send(&self, message: &Value, names: HeaderMap) -> Result<Response, Failure> {
        let session = names.get(SESSION).cloned();
        let request = self
            .client
            .post(self.url.clone())
            .headers(names)
            .header(ACCEPT, ACCEPTED)
            .header(CONTENT_TYPE, JSON)
            .body(message.to_string());
        let sent = request.send().await;
        if message["method"] == "tools/call" && sent.as_ref().is_err_and(|e| !e.is_connect()) {
            return Err(Failure::Other(ended_early(message)));
        }
        self.taken(sent, session)
    }

    fn taken(
        &self,
        sent: reqwest::Result<Response>,
        session: Option<HeaderValue>,
    ) -> Result<Response, Failure> {
        let response = sent.map_err(unreachable)?;
        match (response.status(), session) {
            (status, _) if status.is_success() => Ok(response),
            (StatusCode::UNAUTHORIZED, _) if self.named => Err(Failure::Other(
                "The MCP server refused the value of its header.".to_owned(),
            )),
            (StatusCode::UNAUTHORIZED, _) => Err(Failure::SignIn),
            (StatusCode::NOT_FOUND, Some(session)) => Err(Failure::Gone(session)),
            (status, _) => Err(Failure::Refused(status)),
        }
    }

    async fn read(
        &self,
        mut response: Response,
        asked: &Value,
        pass: bool,
    ) -> Result<Value, Failure> {
        let mut events = Events::of(&response);
        let id = asked.get("id").filter(|_| asked.get("method").is_some());
        let mut answer = id.is_none().then_some(Value::Null);
        loop {
            while let Ok(Some(chunk)) = response.chunk().await {
                for text in events.take(&chunk)? {
                    answer = self.hear(text, id, asked, pass).await.or(answer);
                }
            }
            if let Some(text) = events.rest() {
                answer = self.hear(text, id, asked, pass).await.or(answer);
            }
            if let Some(answer) = answer {
                return Ok(answer);
            }
            let resumed = self.resume(&mut events).await;
            response = resumed.ok_or_else(|| Failure::Other(ended_early(asked)))?;
        }
    }

    async fn resume(&self, events: &mut Events) -> Option<Response> {
        events.last.as_ref()?;
        for _ in 0..RESUMES {
            tokio::time::sleep(events.again).await;
            match self.open(events).await {
                Ok(response) if events.follow(&response) => return Some(response),
                Err(failure) if failure.passes() => {}
                _ => return None,
            }
        }
        None
    }

    async fn open(&self, events: &Events) -> Result<Response, Failure> {
        let names = self.names();
        let session = names.get(SESSION).cloned();
        let mut request = self.client.get(self.url.clone()).headers(names);
        if let Some(last) = &events.last {
            request = request.header(LAST_EVENT, last);
        }
        self.taken(request.header(ACCEPT, EVENTS).send().await, session)
    }

    async fn hear(
        &self,
        text: String,
        id: Option<&Value>,
        asked: &Value,
        pass: bool,
    ) -> Option<Value> {
        let mut answer = None;
        for message in each_message(&text) {
            let read: Value = serde_json::from_str(&message).unwrap_or_default();
            let answers = id.is_some() && read.get("id") == id && read.get("method").is_none();
            if answers
                && asked["method"] == "initialize"
                && let Some(version) = read["result"]["protocolVersion"].as_str()
            {
                lock(&self.state).version = HeaderValue::from_str(version).ok();
            }
            if pass || !answers {
                let _ = self.heard.send(Said::Message(message)).await;
            }
            if answers {
                answer = Some(read);
            }
        }
        answer
    }

    async fn listen(&self) {
        let mut events = Events::default();
        let mut wait = events.again;
        loop {
            match self.open(&events).await {
                Ok(mut response) if events.follow(&response) => {
                    let renewed = tokio::select! {
                        () = self.pass_on(&mut response, &mut events) => false,
                        () = self.begun.notified() => true,
                    };
                    wait = events.again;
                    if renewed {
                        events = Events::default();
                        continue;
                    }
                }
                Err(failure) if failure.passes() => wait = (wait * 2).min(LATEST),
                _ => {
                    self.begun.notified().await;
                    events = Events::default();
                    continue;
                }
            }
            tokio::time::sleep(wait).await;
        }
    }

    async fn pass_on(&self, response: &mut Response, events: &mut Events) {
        while let Ok(Some(chunk)) = response.chunk().await {
            let Ok(texts) = events.take(&chunk) else {
                return;
            };
            for text in texts {
                self.hear(text, None, &Value::Null, true).await;
            }
        }
    }
}

impl Failure {
    fn passes(&self) -> bool {
        match self {
            Self::Unreachable(_) => true,
            Self::Refused(status) => {
                status.is_server_error() || *status == StatusCode::TOO_MANY_REQUESTS
            }
            _ => false,
        }
    }
}

fn ended_early(asked: &Value) -> String {
    let ran = if asked["method"] == "tools/call" {
        "; the call may have run"
    } else {
        ""
    };
    format!("The MCP server ended without an answer{ran}.")
}

fn session_of(response: &Response) -> Option<HeaderValue> {
    response.headers().get(SESSION).cloned()
}

fn unreachable(error: reqwest::Error) -> Failure {
    let error = error.without_url();
    Failure::Unreachable(format!("Could not reach the MCP server: {error}"))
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
    id: Option<HeaderValue>,
    last: Option<HeaderValue>,
    again: Duration,
    limit: usize,
}

impl Default for Events {
    fn default() -> Self {
        Self {
            streamed: false,
            bytes: Vec::new(),
            data: String::new(),
            id: None,
            last: None,
            again: AGAIN,
            limit: crate::api::MAX_MESSAGE_BYTES,
        }
    }
}

impl Events {
    fn of(response: &Response) -> Self {
        let mut events = Self::default();
        events.follow(response);
        events
    }

    fn follow(&mut self, response: &Response) -> bool {
        let kind = response.headers().get(CONTENT_TYPE);
        let kind = kind.and_then(|kind| kind.to_str().ok()).unwrap_or_default();
        *self = Self {
            streamed: kind.to_ascii_lowercase().starts_with("text/event-stream"),
            last: self.last.take(),
            again: self.again,
            ..Self::default()
        };
        self.streamed
    }

    fn take(&mut self, chunk: &[u8]) -> Result<Vec<String>, Failure> {
        let searched = self.bytes.len();
        self.bytes.extend_from_slice(chunk);
        let mut texts = Vec::new();
        if !self.streamed || !self.bytes[searched..].contains(&b'\n') {
            return self.fits(self.unread()).map(|()| texts);
        }
        let end = self.bytes.iter().rposition(|byte| *byte == b'\n');
        let rest = self.bytes.split_off(end.map_or(0, |end| end + 1));
        let lines = std::mem::replace(&mut self.bytes, rest);
        for line in String::from_utf8_lossy(&lines).lines() {
            if line.is_empty() {
                texts.extend(self.event());
            } else if let Some(data) = line.strip_prefix("data:") {
                let data = data.strip_prefix(' ').unwrap_or(data);
                self.fits(data.len())?;
                if !self.data.is_empty() {
                    self.data.push('\n');
                }
                self.data.push_str(data);
            } else if let Some(id) = line.strip_prefix("id:") {
                self.id = HeaderValue::from_str(id.trim()).ok();
            } else if let Some(Ok(wait)) = line.strip_prefix("retry:").map(|ms| ms.trim().parse()) {
                self.again = Duration::from_millis(wait).clamp(SOONEST, LATEST);
            }
        }
        self.fits(self.unread()).map(|()| texts)
    }

    fn unread(&self) -> usize {
        let field = if self.streamed { "data: ".len() } else { 0 };
        self.bytes.len().saturating_sub(field)
    }

    fn fits(&self, more: usize) -> Result<(), Failure> {
        if self.data.len() + more > self.limit {
            return Err(Failure::Other(TOO_LARGE.to_owned()));
        }
        Ok(())
    }

    fn event(&mut self) -> Option<String> {
        if let Some(id) = self.id.take() {
            self.last = (!id.is_empty()).then_some(id);
        }
        let data = std::mem::take(&mut self.data);
        (!data.trim().is_empty()).then_some(data)
    }

    fn rest(&mut self) -> Option<String> {
        if self.streamed {
            let data = std::mem::take(&mut self.data);
            return serde_json::from_str::<Value>(&data).is_ok().then_some(data);
        }
        let text = String::from_utf8_lossy(&std::mem::take(&mut self.bytes)).into_owned();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_message_of_a_stream_has_the_limit_to_itself_however_it_arrives() {
        let stream = |limit| Events {
            streamed: true,
            limit,
            ..Events::default()
        };
        let two = "data: 12345678\n\ndata: 87654321\n\ndata: 1";
        for size in [1, two.len()] {
            let mut events = stream(10);
            let mut heard = Vec::new();
            for chunk in two.as_bytes().chunks(size) {
                heard.extend(events.take(chunk).ok().unwrap());
            }
            assert_eq!(heard, ["12345678", "87654321"]);
        }
        for long in [
            "data: 12345678901\n",
            "data: 123456\ndata: 7890\n",
            "data: 12345678901",
        ] {
            assert!(stream(10).take(long.as_bytes()).is_err(), "{long}");
        }
    }
}
