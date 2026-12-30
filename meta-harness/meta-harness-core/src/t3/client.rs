use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::BoxFuture;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::{Notify, mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;

use super::http::{Fetched, FilePart, Http, Socket};
use super::instances::Instances;
use super::shell::{Shell, Write};
use crate::util::lock;

const RETRY_DELAYS: [Duration; 3] = [
    Duration::from_millis(200),
    Duration::from_millis(500),
    Duration::from_secs(1),
];

const PAUSE: Duration = Duration::from_secs(1);
pub(super) const PAUSE_MOST: Duration = Duration::from_secs(60);

pub const FIRST_WAIT: Duration = Duration::from_secs(10);

pub async fn in_time<T>(answer: impl Future<Output = Result<T, String>>) -> Result<T, String> {
    let late = |_| Err("No answer came in time.".to_owned());
    tokio::time::timeout(FIRST_WAIT, answer)
        .await
        .unwrap_or_else(late)
}

const CLOSED: &str = "T3 closed the connection";
pub(crate) const LOST_CALL: &str =
    "T3 closed the connection before it answered; the call was not sent again";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Failure {
    Refused(String, Value),
    ConnectionLost,
}

pub(crate) struct Pause(Duration);

impl Default for Pause {
    fn default() -> Self {
        Self(PAUSE)
    }
}

impl Pause {
    pub async fn wait(&mut self) {
        let now = self.0;
        self.0 = (now * 2).min(PAUSE_MOST);
        tokio::time::sleep(now).await;
    }
}

type Slot = Arc<Mutex<Option<Failure>>>;

enum Waiter {
    Call(oneshot::Sender<Result<Value, String>>),
    Stream {
        items: mpsc::UnboundedSender<Item>,
        frame: Option<Message>,
        failure: Slot,
    },
}

struct Item {
    value: Value,
    ack: Option<mpsc::UnboundedSender<Message>>,
}

#[derive(Default)]
struct State {
    out: Option<mpsc::UnboundedSender<Message>>,
    serving: Option<tokio::task::AbortHandle>,
    keeper: Option<tokio::task::AbortHandle>,
    waiters: HashMap<String, Waiter>,
    closed: bool,
    gone: Arc<Notify>,
    stopping: bool,
}

type Link = Arc<Mutex<State>>;

#[derive(Clone)]
pub(crate) struct Client {
    link: Link,
    next: Arc<AtomicU64>,
    pub(crate) http: Arc<Http>,
    pub(super) shell: Arc<Shell>,
    pub(super) instances: Arc<Instances>,
}

struct Waiting {
    link: Link,
    id: String,
}

impl Drop for Waiting {
    fn drop(&mut self) {
        lock(&self.link).waiters.remove(&self.id);
    }
}

pub(crate) struct Subscription {
    items: mpsc::UnboundedReceiver<Item>,
    id: String,
    link: Link,
    failure: Slot,
    write: Option<Write>,
}

impl Subscription {
    pub(super) fn id(&self) -> &str {
        &self.id
    }

    pub fn failure(&self) -> Option<Failure> {
        lock(&self.failure).clone()
    }

    pub async fn recv(&mut self) -> Option<Value> {
        let item = self.items.recv().await?;
        Some(self.acked(item))
    }

    pub fn try_recv(&mut self) -> Option<Value> {
        let item = self.items.try_recv().ok()?;
        Some(self.acked(item))
    }

    fn acked(&self, item: Item) -> Value {
        if let Some(write) = &self.write {
            write.done();
        }
        if let Some(ack) = item.ack {
            let _ = ack.send(frame_message(&json!({"_tag": "Ack", "requestId": self.id})));
        }
        item.value
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        let mut state = lock(&self.link);
        let open = state.waiters.remove(&self.id).is_some();
        if let (true, Some(out)) = (open, &state.out) {
            let frame = json!({"_tag": "Interrupt", "requestId": self.id});
            let _ = out.send(frame_message(&frame));
        }
    }
}

pub(super) fn with_id(mut command: Value) -> Value {
    command["commandId"] = json!(super::fresh_id("cmd"));
    command
}

impl Client {
    pub async fn connect(
        origin: &str,
        issue: impl Fn() -> BoxFuture<'static, Result<String, String>> + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let http = Arc::new(Http::new(origin, Arc::new(issue))?);
        let socket = http.orchestration().await?;
        let link: Link = Arc::default();
        let served = install(&link, socket);
        let keeper = tokio::spawn(keep(link.clone(), http.clone(), served));
        lock(&link).keeper = Some(keeper.abort_handle());
        Ok(Self {
            link,
            next: Arc::new(AtomicU64::new(1)),
            http,
            shell: Arc::default(),
            instances: Arc::default(),
        })
    }

    pub async fn asset(&self, name: &str, resource: Value) -> Result<Fetched, String> {
        self.http.get(&self.asset_url(name, resource).await?).await
    }

    pub async fn asset_part(
        &self,
        name: &str,
        resource: Value,
        part: FilePart,
    ) -> Result<(u64, Vec<u8>), String> {
        let url = self.asset_url(name, resource).await?;
        self.http.get_part(&url, part).await
    }

    async fn asset_url(&self, name: &str, resource: Value) -> Result<String, String> {
        let created = self
            .call("assets.createUrl", json!({"resource":resource}))
            .await?;
        created["relativeUrl"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| format!("T3 gave no address for the {name}"))
    }

    pub async fn post(&self, path: &str, body: &Value) -> Result<Value, String> {
        let _write = self.shell.write();
        self.http.post(path, body).await
    }

    pub async fn history(
        &self,
        thread: &str,
        cursor: &str,
        view: Option<&str>,
    ) -> Result<Value, String> {
        self.http.history(thread, cursor, view).await
    }

    fn request(&self, id: &str, frame: Message, waiter: Waiter) -> Result<(), String> {
        let mut state = lock(&self.link);
        if state.closed {
            return Err(CLOSED.to_owned());
        }
        let Some(out) = &state.out else {
            return Err("T3 is reconnecting; try again".to_owned());
        };
        out.send(frame)
            .map_err(|_| "T3 connection is closed".to_owned())?;
        state.waiters.insert(id.to_owned(), waiter);
        Ok(())
    }

    fn next_id(&self) -> String {
        self.next.fetch_add(1, Ordering::Relaxed).to_string()
    }

    pub async fn read<T: serde::de::DeserializeOwned>(
        &self,
        tag: &str,
        payload: Value,
    ) -> Result<T, String> {
        serde_json::from_value(self.call(tag, payload).await?)
            .map_err(|e| format!("T3 answered {tag} unexpectedly: {e}"))
    }

    pub async fn call(&self, tag: &str, payload: Value) -> Result<Value, String> {
        super::instances::check_free(tag, &payload)?;
        self.send(tag, payload).await
    }

    pub(super) async fn send(&self, tag: &str, payload: Value) -> Result<Value, String> {
        let _write = self.shell.writes(tag);
        let id = self.next_id();
        let (reply, answer) = oneshot::channel();
        #[cfg(feature = "test-harness")]
        let loss = crate::harness::mutation::lost(tag, &payload);
        #[cfg(feature = "test-harness")]
        match &loss {
            Some(crate::harness::mutation::Loss::Call) => return Err(LOST_CALL.to_owned()),
            Some(crate::harness::mutation::Loss::CallFailure) => {
                return Err("T3 failed.".to_owned());
            }
            Some(crate::harness::mutation::Loss::CallAfter(tag, payload)) => {
                Box::pin(self.call(tag, payload.clone())).await?;
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
            _ => {}
        }
        #[cfg(feature = "test-harness")]
        let hold = crate::harness::mutation::take(tag, &payload);
        self.request(&id, request_frame(&id, tag, payload), Waiter::Call(reply))?;
        let _waiter = Waiting {
            link: self.link.clone(),
            id,
        };
        #[cfg(feature = "test-harness")]
        if let Some(hold) = hold {
            hold.dispatched().await;
        }
        let answer = answer.await.map_err(|_| LOST_CALL.to_owned())?;
        #[cfg(feature = "test-harness")]
        match loss {
            Some(crate::harness::mutation::Loss::AnswerFailure(until)) => {
                let _ = until.await;
                Err("T3 failed.".to_owned())
            }
            Some(crate::harness::mutation::Loss::AnswerAfter(tag, payload)) => {
                Box::pin(self.call(tag, payload)).await?;
                answer
            }
            Some(crate::harness::mutation::Loss::AnswerHeld(until)) => {
                let _ = until.await;
                answer
            }
            Some(crate::harness::mutation::Loss::CallAfter(..)) | None => answer,
            Some(_) => Err(LOST_CALL.to_owned()),
        }
        #[cfg(not(feature = "test-harness"))]
        answer
    }

    pub async fn command(&self, tag: &str, payload: Value) -> Result<Value, String> {
        self.call(tag, with_id(payload)).await
    }

    pub async fn stream(&self, tag: &str, payload: Value) -> Result<Subscription, String> {
        self.open_stream(tag, payload, true)
    }

    pub async fn follow(&self, tag: &str, payload: Value, mut take: impl FnMut(Value)) {
        let mut pause = Pause::default();
        loop {
            if let Ok(mut stream) = self.stream(tag, payload.clone()).await {
                while let Some(value) = stream.recv().await {
                    pause = Pause::default();
                    take(value);
                }
            }
            pause.wait().await;
        }
    }

    pub async fn first(&self, tag: &str) -> Result<Option<Value>, String> {
        let mut stream = self.stream(tag, json!({})).await?;
        Ok(tokio::time::timeout(FIRST_WAIT, stream.recv())
            .await
            .ok()
            .flatten())
    }

    pub async fn dispatch(&self, command: Value) -> Result<(), String> {
        self.command("orchestration.dispatchCommand", command)
            .await
            .map(|_| ())
    }

    pub async fn action(&self, tag: &str, payload: Value) -> Result<Subscription, String> {
        let mut stream = self.once(tag, payload)?;
        stream.write = Some(self.shell.write());
        Ok(stream)
    }

    pub(super) fn once(&self, tag: &str, payload: Value) -> Result<Subscription, String> {
        self.open_stream(tag, payload, false)
    }

    pub(super) fn closed(&self) -> bool {
        lock(&self.link).closed
    }

    pub(super) async fn gone(&self) {
        let gone = {
            let state = lock(&self.link);
            if state.closed {
                return;
            }
            state.gone.clone().notified_owned()
        };
        gone.await;
    }

    pub(super) async fn rest(&self, pause: &mut Pause) {
        tokio::select! {
            () = self.gone() => {}
            () = pause.wait() => {}
        }
    }

    pub fn open(&self) -> Result<(), String> {
        if self.closed() {
            return Err(CLOSED.to_owned());
        }
        Ok(())
    }

    pub(super) fn streams(&self, id: &str) -> bool {
        lock(&self.link).waiters.contains_key(id)
    }

    fn open_stream(&self, tag: &str, payload: Value, resend: bool) -> Result<Subscription, String> {
        let id = self.next_id();
        let (items, receiver) = mpsc::unbounded_channel();
        let frame = request_frame(&id, tag, payload);
        let failure = Slot::default();
        self.request(
            &id,
            frame.clone(),
            Waiter::Stream {
                items,
                frame: resend.then_some(frame),
                failure: failure.clone(),
            },
        )?;
        Ok(Subscription {
            items: receiver,
            id,
            link: self.link.clone(),
            failure,
            write: None,
        })
    }

    pub fn close(&self) {
        let mut state = lock(&self.link);
        state.stopping = true;
        if let Some(serving) = state.serving.take() {
            serving.abort();
        }
        if let Some(keeper) = state.keeper.take() {
            keeper.abort();
            disconnect(&mut state, true);
        }
    }
}

async fn keep(link: Link, http: Arc<Http>, mut served: JoinHandle<()>) {
    loop {
        let _ = served.await;
        disconnect(&mut lock(&link), false);
        match reconnect(&http, &link).await {
            Some(socket) => served = install(&link, socket),
            None => {
                disconnect(&mut lock(&link), true);
                return;
            }
        }
    }
}

async fn reconnect(http: &Http, link: &Link) -> Option<Socket> {
    for delay in std::iter::once(Duration::ZERO).chain(RETRY_DELAYS) {
        tokio::time::sleep(delay).await;
        if lock(link).stopping {
            return None;
        }
        if let Ok(socket) = http.orchestration().await {
            return (!lock(link).stopping).then_some(socket);
        }
    }
    None
}

fn install(link: &Link, socket: Socket) -> JoinHandle<()> {
    let (out, outgoing) = mpsc::unbounded_channel();
    let serving = tokio::spawn(serve(socket, outgoing, out.clone(), link.clone()));
    {
        let mut state = lock(link);
        for waiter in state.waiters.values() {
            if let Waiter::Stream {
                frame: Some(frame), ..
            } = waiter
            {
                let _ = out.send(frame.clone());
            }
        }
        state.out = Some(out);
        if state.stopping {
            serving.abort();
        } else {
            state.serving = Some(serving.abort_handle());
        }
    }
    serving
}

fn disconnect(state: &mut State, permanent: bool) {
    state.out = None;
    if permanent {
        state.closed = true;
        state.gone.notify_waiters();
    }
    let ended = state.waiters.extract_if(|_, waiter| {
        permanent || !matches!(waiter, Waiter::Stream { frame: Some(_), .. })
    });
    for (_, waiter) in ended {
        match waiter {
            Waiter::Call(reply) => drop(reply.send(Err(LOST_CALL.to_owned()))),
            Waiter::Stream { failure, .. } => *lock(&failure) = Some(Failure::ConnectionLost),
        }
    }
}

async fn serve(
    socket: Socket,
    mut outgoing: mpsc::UnboundedReceiver<Message>,
    ack: mpsc::UnboundedSender<Message>,
    link: Link,
) {
    let (mut sink, mut source) = socket.split();
    let write = async {
        while let Some(message) = outgoing.recv().await {
            if sink.send(message).await.is_err() {
                break;
            }
        }
    };
    let read = async {
        while let Some(Ok(message)) = source.next().await {
            let Message::Text(text) = message else {
                continue;
            };
            let Ok(value) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            match value {
                Value::Array(frames) => {
                    for frame in frames {
                        dispatch(&link, &ack, frame);
                    }
                }
                frame => dispatch(&link, &ack, frame),
            }
        }
    };
    tokio::select! {
        () = write => {}
        () = read => {}
    }
}

fn dispatch(link: &Link, ack: &mpsc::UnboundedSender<Message>, mut frame: Value) {
    let Some(Value::String(request_id)) = frame.get_mut("requestId").map(Value::take) else {
        return;
    };
    match frame["_tag"].as_str() {
        Some("Chunk") => {
            let values = frame.get_mut("values").and_then(Value::as_array_mut);
            let state = lock(link);
            match (state.waiters.get(&request_id), values) {
                (Some(Waiter::Stream { items, .. }), Some(values)) if !values.is_empty() => {
                    let len = values.len();
                    for (index, value) in values.drain(..).enumerate() {
                        let last = index + 1 == len;
                        let _ = items.send(Item {
                            value,
                            ack: last.then(|| ack.clone()),
                        });
                    }
                }
                _ => {
                    let _ = ack.send(frame_message(
                        &json!({"_tag": "Ack", "requestId": request_id}),
                    ));
                }
            }
        }
        Some("Exit") => {
            let result = if frame["exit"]["_tag"] == "Success" {
                Ok(frame["exit"]["value"].take())
            } else {
                Err(frame["exit"]["cause"].take())
            };
            match lock(link).waiters.remove(&request_id) {
                Some(Waiter::Call(reply)) => {
                    let _ = reply.send(result.map_err(|cause| reason_of(&cause).0));
                }
                Some(Waiter::Stream { failure, .. }) => {
                    if let Err(cause) = result {
                        let (text, reason) = reason_of(&cause);
                        *lock(&failure) = Some(Failure::Refused(text, reason));
                    }
                }
                None => {}
            }
        }
        _ => {}
    }
}

const THREAD_ID_TAKEN: &str = "T3 already has a thread with this id.";

pub(crate) fn thread_id_taken(error: &str, thread: &str) -> bool {
    error == THREAD_ID_TAKEN
        || error == format!("Thread {thread} already exists. Use a new thread id.")
}

fn reason_of(cause: &Value) -> (String, Value) {
    let causes = cause
        .as_array()
        .map_or(std::slice::from_ref(cause), Vec::as_slice);
    let mut reasons = causes.iter().map(|cause| {
        &cause[if cause["_tag"] == "Die" {
            "defect"
        } else {
            "error"
        }]
    });
    reasons
        .clone()
        .find_map(|reason| {
            let taken = (reason["threadIdTaken"] == true).then_some(THREAD_ID_TAKEN);
            let setup = (reason["_tag"] == "ProviderSetupError").then_some(&reason["detail"]);
            let text = taken
                .or(reason["message"].as_str())
                .or(setup.and_then(Value::as_str))
                .or(reason.as_str())?;
            Some((text.to_owned(), reason.clone()))
        })
        .unwrap_or_else(|| {
            let first = reasons.find(|reason| !reason.is_null());
            (cause.to_string(), first.cloned().unwrap_or_default())
        })
}

fn request_frame(id: &str, tag: &str, payload: Value) -> Message {
    frame_message(
        &json!({"_tag": "Request", "id": id, "tag": tag, "payload": payload, "headers": []}),
    )
}

fn frame_message(frame: &Value) -> Message {
    Message::Text(frame.to_string().into())
}

#[cfg(test)]
impl Client {
    pub(crate) fn waiting(&self) -> usize {
        lock(&self.link).waiters.len()
    }

    pub(crate) fn connected(&self) -> bool {
        lock(&self.link).out.is_some()
    }
}
