use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use futures_util::StreamExt;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::error::UrlError;
use tokio_tungstenite::tungstenite::handshake::client::Request;
use tokio_tungstenite::tungstenite::http::{HeaderValue, Response, StatusCode, Uri};

use crate::api::{self, Call, Reply};
use crate::backlog::{self, MOST_BYTES, backlog};
use crate::service::listener::in_tailscale;
use crate::util::{TIMEOUT, json_size, lock};

pub(crate) mod branch_heads;
mod calls;
mod device_calls;
mod handles;
pub(crate) mod traffic;

pub use crate::t3::fresh_id;
pub use device_calls::{DeviceLine, DeviceReader, DeviceWriter};
pub use handles::{Git, Project, Thread};
use traffic::{Counted, Heard, Line};

pub struct LineageChanges(crate::Watch<()>);

impl LineageChanges {
    pub async fn changed(&mut self) -> bool {
        self.0.changed().await.is_some()
    }
}

const LOST_CALL: &str =
    "Meta-Harness closed the connection before it answered; the call was not sent again";
const LOST_STREAM: &str = "Meta-Harness closed the connection before the stream ended";
const BEHIND: &str =
    "The stream fell behind and was cancelled, so some of its items were not delivered";

const LATE: &str = "it did not answer in time.";
const UNENCRYPTED: &str = "the address leads neither to this computer nor into Tailscale, so the \
     connection would not be encrypted. No code or token was sent. Check that Tailscale is on, and use an \
     address that meta invite prints.";

pub const SERVICE_LOG: &str = "On Linux run `journalctl --user -u meta-harness.service`. \
    On macOS and Windows see `service.log` in the data folder.";
const START: &str = "Run `meta serve` now or `meta service install` for startup at login.";

const CONNECTION_ERRORS: [&str; 3] = [
    "Meta-Harness closed the connection",
    "Meta-Harness is not running",
    "Could not reach Meta-Harness",
];

pub fn answer_lost(error: &str) -> bool {
    matches!(
        error,
        LOST_CALL | crate::t3::LOST_CALL | crate::t3::LATE_CALL
    )
}

pub fn connection_lost(error: &str) -> bool {
    CONNECTION_ERRORS
        .iter()
        .any(|start| error.starts_with(start))
}

const T3_CONNECTION_ERRORS: [&str; 3] = [
    "T3 closed the connection",
    "T3 connection is closed",
    "T3 is reconnecting",
];

pub fn may_pass(error: &str) -> bool {
    connection_lost(error)
        || error == crate::t3::LATE_CALL
        || error == BEHIND
        || T3_CONNECTION_ERRORS
            .iter()
            .any(|start| error.starts_with(start))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OlderSide {
    Host,
    Client,
}

const HOST_OLDER: &str = "Meta-Harness on this agent host is older than this client";
const CLIENT_OLDER: &str = "This client is older than Meta-Harness on this agent host";

pub fn older_side(error: &str) -> Option<OlderSide> {
    if error.starts_with(HOST_OLDER) {
        Some(OlderSide::Host)
    } else if error.starts_with(CLIENT_OLDER) {
        Some(OlderSide::Client)
    } else {
        None
    }
}

fn refused_version(response: &Response<Option<Vec<u8>>>) -> String {
    let needs = api::API_VERSION;
    let speaks = response
        .headers()
        .get(api::API_HEADER)
        .and_then(|version| version.to_str().ok()?.parse::<u32>().ok());
    match speaks {
        Some(speaks) if speaks < needs => format!(
            "{HOST_OLDER}: it speaks API version {speaks}, this client needs {needs}. Update Meta-Harness there, or restart it if it was just updated."
        ),
        Some(speaks) if speaks > needs => format!(
            "{CLIENT_OLDER}, which speaks API version {speaks}; this client needs {needs}. Update this client."
        ),
        _ => format!(
            "Meta-Harness speaks another API version; this client needs {needs}. Restart Meta-Harness, or update whichever side is older."
        ),
    }
}

#[derive(Clone)]
enum Endpoint {
    Fixed { url: String, token: String },
    File(PathBuf),
    Held,
}

impl Endpoint {
    async fn resolve(&self, reconnecting: bool) -> Result<(String, String), String> {
        match self {
            Self::Held => {
                Err("Meta-Harness closed the connection before the request was sent.".to_owned())
            }
            Self::Fixed { url, token } => Ok((url.clone(), token.clone())),
            Self::File(path) => {
                let file = path.clone();
                tokio::task::spawn_blocking(move || local_connection(&file, reconnecting))
                    .await
                    .map_err(|_| "Could not read the Meta-Harness connection file.")?
            }
        }
    }
}

fn local_connection(path: &Path, reconnecting: bool) -> Result<(String, String), String> {
    use std::fs::{File, TryLockError};
    use std::io::ErrorKind;

    let text = match std::fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => return Err(format!("Could not read {}: {e}", path.display())),
    };
    let lock = path.with_file_name("service.lock");
    let held = match File::open(&lock) {
        Ok(file) => match file.try_lock_shared() {
            Ok(()) => false,
            Err(TryLockError::WouldBlock) => true,
            Err(TryLockError::Error(e)) => {
                return Err(format!("Could not check {}: {e}", lock.display()));
            }
        },
        Err(e) if e.kind() == ErrorKind::NotFound => false,
        Err(e) => return Err(format!("Could not open {}: {e}", lock.display())),
    };
    let waiting = "Could not reach Meta-Harness while its connection is changing.";
    if !held {
        return Err(if reconnecting {
            waiting.to_owned()
        } else {
            format!(
                "Meta-Harness is not running: {} is not held. {START} {SERVICE_LOG}",
                lock.display()
            )
        });
    }
    let text = text.ok_or(waiting)?;
    let value: Value =
        serde_json::from_str(&text).map_err(|e| format!("{} is damaged: {e}", path.display()))?;
    let pid = value["pid"]
        .as_u64()
        .and_then(|pid| u32::try_from(pid).ok())
        .ok_or(waiting)?;
    if crate::platform::process(pid)?.is_none() {
        return Err(waiting.to_owned());
    }
    match (value["url"].as_str(), value["token"].as_str()) {
        (Some(url), Some(token)) => Ok((url.to_owned(), token.to_owned())),
        _ => Err(format!("{} names no address and token.", path.display())),
    }
}

enum Waiter {
    Call(oneshot::Sender<Result<Value, String>>),
    Stream {
        first: Option<oneshot::Sender<Result<Value, String>>>,
        items: backlog::Sender<Value>,
        failed: oneshot::Sender<String>,
    },
}

impl Waiter {
    fn fail(self, reason: Option<String>) {
        match self {
            Self::Call(reply)
            | Self::Stream {
                first: Some(reply), ..
            } => drop(reply.send(Err(reason.unwrap_or_else(|| LOST_CALL.to_owned())))),
            Self::Stream { failed, .. } => {
                drop(failed.send(reason.unwrap_or_else(|| LOST_STREAM.to_owned())))
            }
        }
    }
}

struct Link {
    probe: Arc<tokio::sync::Notify>,
    out: mpsc::UnboundedSender<Message>,
    waiters: Arc<Mutex<Option<HashMap<u64, Waiter>>>>,
    next: AtomicU64,
}

fn attend<S>(socket: WebSocketStream<Counted<S>>) -> Arc<Link>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (mut sink, mut line) = Line::split(socket);
    let (out, mut outgoing) = mpsc::unbounded_channel::<Message>();
    let waiters: Arc<Mutex<Option<HashMap<u64, Waiter>>>> =
        Arc::new(Mutex::new(Some(HashMap::new())));
    let writer = tokio::spawn(async move {
        while let Some(message) = outgoing.recv().await {
            if sink.send(message).await.is_err() {
                break;
            }
        }
        let _ = sink.close().await;
    });
    let read = waiters.clone();
    let cancel = out.downgrade();
    let probe = Arc::new(tokio::sync::Notify::new());
    let probed = probe.clone();
    tokio::spawn(async move {
        loop {
            let heard = tokio::select! {
                biased;
                heard = line.next() => heard,
                () = probed.notified() => {
                    if let Some(out) = cancel.upgrade() {
                        let _ = out.send(line.probe());
                    }
                    continue;
                }
            };
            match heard {
                Some(Heard::Text(text)) => {
                    if let Ok(reply) = serde_json::from_str::<Reply>(&text) {
                        deliver(&read, &cancel, reply);
                    }
                }
                Some(Heard::Beat) => {
                    if let Some(out) = cancel.upgrade() {
                        let _ = out.send(Message::Pong(Vec::new().into()));
                    }
                }
                None => break,
            }
        }
        writer.abort();
        for (_, waiter) in lock(&read).take().into_iter().flatten() {
            waiter.fail(None);
        }
    });
    Arc::new(Link {
        probe,
        out,
        waiters,
        next: AtomicU64::new(1),
    })
}

struct Inner {
    endpoint: Endpoint,
    client: String,
    link: tokio::sync::Mutex<Option<Arc<Link>>>,
    failed: Mutex<(u64, String)>,
    threads: tokio::sync::Mutex<crate::thread_list::ThreadList>,
    heads: branch_heads::BranchHeads,
}

#[derive(Clone)]
pub struct Host {
    liquid: bool,
    inner: Arc<Inner>,
}

impl Host {
    pub fn for_liquid(mut self) -> Self {
        self.liquid = true;
        self
    }

    pub async fn connect(home: &Path, client: &str) -> Result<Self, String> {
        Self::open(
            Endpoint::File(home.join(crate::service::CONNECTION_FILE)),
            client,
        )
        .await
    }

    pub async fn connect_to(url: &str, token: &str, client: &str) -> Result<Self, String> {
        Self::open(
            Endpoint::Fixed {
                url: url.to_owned(),
                token: token.to_owned(),
            },
            client,
        )
        .await
    }

    async fn open(endpoint: Endpoint, client: &str) -> Result<Self, String> {
        let host = Self {
            liquid: false,
            inner: Arc::new(Inner {
                endpoint,
                client: client.to_owned(),
                link: tokio::sync::Mutex::default(),
                failed: Mutex::default(),
                threads: tokio::sync::Mutex::default(),
                heads: Default::default(),
            }),
        };
        host.link().await?;
        Ok(host)
    }

    #[cfg(test)]
    pub(crate) async fn over(stream: impl AsyncRead + AsyncWrite + Unpin + Send + 'static) -> Self {
        let url = "ws://localhost".to_owned();
        let request = handshake(&url, &[]).unwrap();
        let link = attend(upgrade(request, stream).await.unwrap());
        let token = String::new();
        Self {
            liquid: false,
            inner: Arc::new(Inner {
                endpoint: Endpoint::Fixed { url, token },
                client: "test".to_owned(),
                link: tokio::sync::Mutex::new(Some(link)),
                failed: Mutex::default(),
                threads: tokio::sync::Mutex::default(),
                heads: Default::default(),
            }),
        }
    }

    async fn link(&self) -> Result<Arc<Link>, String> {
        let failures = || lock(&self.inner.failed).0;
        let before = failures();
        let mut slot = self.inner.link.lock().await;
        if let Some(link) = slot.as_ref()
            && lock(&link.waiters).is_some()
        {
            return Ok(link.clone());
        }
        if failures() != before {
            return Err(lock(&self.inner.failed).1.clone());
        }
        match self.dialed(slot.is_some()).await {
            Ok(link) => {
                *slot = Some(link.clone());
                Ok(link)
            }
            Err(error) => {
                let mut failed = lock(&self.inner.failed);
                *failed = (failed.0 + 1, error.clone());
                Err(error)
            }
        }
    }

    async fn dialed(&self, reconnecting: bool) -> Result<Arc<Link>, String> {
        let (url, token) = self.inner.endpoint.resolve(reconnecting).await?;
        let bearer = format!("Bearer {token}");
        let request = handshake(
            &url,
            &[
                ("authorization", bearer.as_str()),
                (api::CLIENT_HEADER, self.inner.client.as_str()),
            ],
        )?;
        let socket = dial(&url, request).await?.map_err(|e| match e {
            tokio_tungstenite::tungstenite::Error::Http(response)
                if response.status() == StatusCode::UPGRADE_REQUIRED =>
            {
                refused_version(&response)
            }
            tokio_tungstenite::tungstenite::Error::Http(response)
                if response.status() == StatusCode::UNAUTHORIZED =>
            {
                match self.inner.endpoint {
                    Endpoint::File(_) => format!(
                        "Meta-Harness at {url} does not accept the token in connection.json; \
                         restart Meta-Harness."
                    ),
                    Endpoint::Fixed { .. } | Endpoint::Held => format!(
                        "Meta-Harness at {url} no longer accepts this device's pairing; pair this \
                         device again."
                    ),
                }
            }
            e => format!("Could not reach Meta-Harness at {url}: {e}"),
        })?;
        Ok(attend(socket))
    }

    pub async fn identified(&self) -> Result<(String, Self), String> {
        let held = Self {
            liquid: self.liquid,
            inner: Arc::new(Inner {
                endpoint: Endpoint::Held,
                client: self.inner.client.clone(),
                link: tokio::sync::Mutex::new(Some(self.link().await?)),
                failed: Mutex::default(),
                threads: tokio::sync::Mutex::default(),
                heads: Default::default(),
            }),
        };
        Ok((held.environment_id().await?, held))
    }

    pub async fn probe(&self) {
        if let Some(link) = self.inner.link.lock().await.as_ref() {
            link.probe.notify_one();
        }
    }

    pub(crate) async fn call<T: DeserializeOwned>(
        &self,
        call: impl Into<Call>,
    ) -> Result<T, String> {
        let link = self.link().await?;
        let id = link.next.fetch_add(1, Ordering::Relaxed);
        let call = call.into();
        let call = match self.liquid {
            true => Call::Liquid(Box::new(call)),
            false => call,
        };
        let (answer, answered) = oneshot::channel();
        send(
            &link,
            id,
            Waiter::Call(answer),
            &api::Request::Call {
                id,
                call: Box::new(call),
            },
        )?;
        let _waiter = WaiterGuard { link, id };
        answer_value(answered).await
    }

    pub async fn update(
        &self,
        to: api::UpdateTo,
    ) -> Result<(PathBuf, Stream<api::UpdateStep>), String> {
        self.stream(api::Stream::Update(to)).await
    }

    async fn items<T: DeserializeOwned>(&self, stream: api::Stream) -> Result<Stream<T>, String> {
        let ((), items) = self.stream(stream).await?;
        Ok(items)
    }

    async fn changes(&self, stream: api::Stream) -> Result<LineageChanges, String> {
        self.watch(stream).await.map(LineageChanges)
    }

    async fn watch<T: DeserializeOwned + Send + Sync + 'static>(
        &self,
        stream: api::Stream,
    ) -> Result<crate::Watch<T>, String> {
        let (first, items) = self.stream(stream).await?;
        Ok(crate::Watch::from_stream(first, items))
    }

    async fn stream<F: DeserializeOwned, T: DeserializeOwned>(
        &self,
        stream: api::Stream,
    ) -> Result<(F, Stream<T>), String> {
        let link = self.link().await?;
        let id = link.next.fetch_add(1, Ordering::Relaxed);
        let (first, answered) = oneshot::channel();
        let (failed, failure) = oneshot::channel();
        let stream = match stream {
            api::Stream::ScheduledTasks if self.liquid => api::Stream::LiquidTasks(None),
            api::Stream::Automations { root, id } if self.liquid => {
                api::Stream::LiquidTasks(Some((root, id)))
            }
            other => other,
        };
        let credited = matches!(
            stream,
            api::Stream::BrowserView { .. }
                | api::Stream::TakeDeviceCall(_)
                | api::Stream::CallDevice(_)
        );
        let (items, receiver) = backlog(MOST_BYTES);
        let waiter = Waiter::Stream {
            first: Some(first),
            items,
            failed,
        };
        send(&link, id, waiter, &api::Request::Stream { id, stream })?;
        let stream = Stream {
            receiver,
            failure,
            id,
            link,
            credited,
            items: std::marker::PhantomData,
        };
        Ok((answer_value(answered).await?, stream))
    }
}

async fn answer_value<T: DeserializeOwned>(
    answered: oneshot::Receiver<Result<Value, String>>,
) -> Result<T, String> {
    serde_json::from_value(answered.await.map_err(|_| LOST_CALL.to_owned())??)
        .map_err(|e| format!("Meta-Harness answered unexpectedly: {e}"))
}

#[cfg(test)]
impl Host {
    pub(crate) async fn waiting(&self) -> usize {
        let slot = self.inner.link.lock().await;
        slot.as_ref()
            .and_then(|link| lock(&link.waiters).as_ref().map(HashMap::len))
            .unwrap_or(0)
    }
}

pub(crate) fn handshake(url: &str, headers: &[(&'static str, &str)]) -> Result<Request, String> {
    let version = api::API_VERSION.to_string();
    let mut request = url
        .into_client_request()
        .map_err(|e| format!("Bad Meta-Harness address {url}: {e}"))?;
    for (name, value) in headers
        .iter()
        .copied()
        .chain([(api::API_HEADER, version.as_str())])
    {
        let value =
            HeaderValue::from_str(value).map_err(|_| format!("{name} is not a header value."))?;
        request.headers_mut().insert(name, value);
    }
    Ok(request)
}

pub fn check_address(address: &str) -> Result<(), String> {
    if address.starts_with("ws://") {
        Ok(())
    } else {
        Err("Enter the address as ws://HOST:PORT, as meta invite prints it.".to_owned())
    }
}

async fn upgrade<S: AsyncRead + AsyncWrite + Unpin>(
    request: Request,
    stream: S,
) -> tokio_tungstenite::tungstenite::Result<WebSocketStream<Counted<S>>> {
    let stream = Counted::new(stream);
    let config = Some(api::socket_config());
    let (socket, _) = tokio_tungstenite::client_async_with_config(request, stream, config).await?;
    Ok(socket)
}

pub(crate) fn encrypted(ip: IpAddr) -> bool {
    let ip = ip.to_canonical();
    ip.is_loopback() || in_tailscale(&ip)
}

async fn encrypted_peers(uri: &Uri) -> tokio_tungstenite::tungstenite::Result<Vec<SocketAddr>> {
    let host = uri.host().filter(|_| uri.scheme_str() == Some("ws"));
    let host = host.ok_or(UrlError::UnsupportedUrlScheme)?;
    let address = format!("{host}:{}", uri.port_u16().unwrap_or(80));
    let found = tokio::net::lookup_host(address).await?;
    Ok(found.filter(|peer| encrypted(peer.ip())).collect())
}

async fn open(
    request: Request,
    peers: &[SocketAddr],
) -> tokio_tungstenite::tungstenite::Result<WebSocketStream<Counted<TcpStream>>> {
    let stream = TcpStream::connect(peers).await?;
    stream.set_nodelay(true)?;
    upgrade(request, stream).await
}

async fn dial(
    url: &str,
    request: Request,
) -> Result<tokio_tungstenite::tungstenite::Result<WebSocketStream<Counted<TcpStream>>>, String> {
    tokio::time::timeout(TIMEOUT, async {
        match encrypted_peers(request.uri()).await {
            Ok(peers) if peers.is_empty() => Err(UNENCRYPTED),
            Ok(peers) => Ok(open(request, &peers).await),
            Err(error) => Ok(Err(error)),
        }
    })
    .await
    .unwrap_or(Err(LATE))
    .map_err(|reason| format!("Could not reach Meta-Harness at {url}: {reason}"))
}

pub async fn pair(address: &str, code: &str, client: &str) -> Result<api::Pairing, String> {
    check_address(address)?;
    let request = handshake(
        address,
        &[(api::PAIRING_HEADER, code), (api::CLIENT_HEADER, client)],
    )?;
    let mut socket = dial(address, request).await?.map_err(|e| match e {
        tokio_tungstenite::tungstenite::Error::Http(response)
            if response.status() == StatusCode::UPGRADE_REQUIRED =>
        {
            refused_version(&response)
        }
        tokio_tungstenite::tungstenite::Error::Http(response) => refusal(&response),
        e => format!("Could not reach Meta-Harness at {address}: {e}"),
    })?;
    let answer = tokio::time::timeout(TIMEOUT, async {
        loop {
            match socket.next().await {
                Some(Ok(Message::Text(text))) => return Some(text),
                Some(Ok(_)) => {}
                _ => return None,
            }
        }
    })
    .await
    .ok()
    .flatten()
    .ok_or_else(|| format!("Meta-Harness at {address} did not answer the pairing."))?;
    let _ = socket.close(None).await;
    serde_json::from_str(&answer).map_err(|e| format!("Meta-Harness answered unexpectedly: {e}"))
}

fn refusal(response: &Response<Option<Vec<u8>>>) -> String {
    let body = response.body().as_deref().unwrap_or_default();
    let reason = String::from_utf8_lossy(body).trim().to_owned();
    if reason.is_empty() {
        format!("Meta-Harness refused the pairing ({}).", response.status())
    } else {
        reason
    }
}

fn frame(request: &api::Request) -> Result<Message, String> {
    let text = serde_json::to_string(request)
        .map_err(|error| format!("The request cannot be sent: {error}."))?;
    Ok(Message::Text(text.into()))
}

fn tell(out: &mpsc::UnboundedSender<Message>, request: &api::Request) {
    if let Ok(message) = frame(request) {
        let _ = out.send(message);
    }
}

fn send(link: &Link, id: u64, waiter: Waiter, request: &api::Request) -> Result<(), String> {
    let message = frame(request)?;
    let mut waiters = lock(&link.waiters);
    let waiters = waiters
        .as_mut()
        .ok_or("Meta-Harness closed the connection")?;
    waiters.insert(id, waiter);
    link.out.send(message).map_err(|_| {
        waiters.remove(&id);
        "Meta-Harness closed the connection".to_owned()
    })
}

fn deliver(
    waiters: &Mutex<Option<HashMap<u64, Waiter>>>,
    out: &mpsc::WeakUnboundedSender<Message>,
    reply: Reply,
) {
    let mut guard = lock(waiters);
    let Some(waiters) = guard.as_mut() else {
        return;
    };
    match reply {
        Reply::Ok { id, ok } => match waiters.get_mut(&id) {
            Some(Waiter::Stream { first, .. }) => {
                if let Some(first) = first.take() {
                    let _ = first.send(Ok(ok));
                }
            }
            Some(Waiter::Call(_)) => {
                if let Some(Waiter::Call(answer)) = waiters.remove(&id) {
                    let _ = answer.send(Ok(ok));
                }
            }
            None => {}
        },
        Reply::Error { id, error } => {
            if let Some(waiter) = waiters.remove(&id) {
                waiter.fail(Some(error));
            }
        }
        Reply::Item { id, item } => {
            let full = match waiters.get(&id) {
                Some(Waiter::Stream { items, .. }) => {
                    let bytes = json_size(&item);
                    !items.send(item, bytes)
                }
                _ => false,
            };
            if full {
                if let Some(Waiter::Stream { failed, .. }) = waiters.remove(&id) {
                    drop(failed.send(BEHIND.to_owned()));
                }
                if let Some(out) = out.upgrade() {
                    let behind = true;
                    tell(&out, &api::Request::Cancel { cancel: id, behind });
                }
            }
        }
        Reply::End { id, .. } => {
            waiters.remove(&id);
        }
    }
}

struct WaiterGuard {
    link: Arc<Link>,
    id: u64,
}

impl Drop for WaiterGuard {
    fn drop(&mut self) {
        if let Some(waiters) = lock(&self.link.waiters).as_mut() {
            waiters.remove(&self.id);
        }
    }
}

pub struct Stream<T> {
    receiver: backlog::Receiver<Value>,
    failure: oneshot::Receiver<String>,
    id: u64,
    link: Arc<Link>,
    credited: bool,
    items: std::marker::PhantomData<fn() -> T>,
}

impl<T: DeserializeOwned> Stream<T> {
    pub async fn recv(&mut self) -> Result<Option<T>, String> {
        let Some(value) = self.receiver.recv().await else {
            return match self.failure.try_recv() {
                Ok(error) => Err(error),
                Err(_) => Ok(None),
            };
        };
        if self.credited {
            tell(&self.link.out, &api::Request::Credit { credit: self.id });
        }
        serde_json::from_value(value)
            .map(Some)
            .map_err(|e| format!("Meta-Harness answered unexpectedly: {e}"))
    }
}

impl<T> Drop for Stream<T> {
    fn drop(&mut self) {
        let open = lock(&self.link.waiters)
            .as_mut()
            .is_some_and(|w| w.remove(&self.id).is_some());
        if open {
            let (cancel, behind) = (self.id, false);
            tell(&self.link.out, &api::Request::Cancel { cancel, behind });
        }
    }
}
