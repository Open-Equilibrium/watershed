use std::collections::HashMap;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

use base64::Engine as _;
use futures_util::future::BoxFuture;
use futures_util::stream::{BoxStream, unfold};
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore, mpsc};
use tokio::task::{AbortHandle, JoinHandle};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};

mod admit;
mod adoption;
pub(crate) mod agents;
mod browser;
pub(crate) mod calls;
pub(crate) mod carry;
pub(crate) mod config;
mod device_calls;
pub(crate) mod followed;
mod freed;
pub(crate) mod listener;
mod preview;
pub(crate) mod sets;
pub(crate) mod tools;
pub(crate) mod undo;

use crate::api::{
    self, Call, Checkout, HostCall, HostsCall, ProjectCall, Reply, Stream, ThreadCall, UpdateStep,
    UpdateTo,
};
use crate::backlog::{self, MOST_BYTES};
use crate::config::{Homes, Person, provider_instances, sign_out_codex};
use crate::device_threads::{DeviceThreads, Pairing};
use crate::hosts::{self, Access, ClientKind, Links};
use crate::store::{Store, now_ms};
use crate::thread::{Leaving, Resumed, Watching};
use crate::thread_list::ThreadLedger;

use crate::remote::traffic::{Counted, Heard, Line};
use crate::{AcpAgent, AgentEvent, Host, Project, Thread, ThreadEvent, Watch};
use admit::{Admission, Caller, Listener, admit, header, revoked};

pub const CONNECTION_FILE: &str = "connection.json";

const OUTGOING: usize = 256;

const HANDSHAKES: usize = 32;

const HANDSHAKE: std::time::Duration = std::time::Duration::from_secs(10);

const REQUESTS: usize = 256;

const REFUSED_CALL: &str = "This client may not make that call.";

const NO_UPDATES: &str = "This Meta-Harness was not started by an installation, so it cannot \
    update itself. Start it with the login service or `meta serve` of an installation.";

const REVOKED: usize = 64;
const ANNOUNCED: usize = 64;

pub fn default_home() -> Result<PathBuf, String> {
    match std::env::var_os("META_HARNESS_HOME") {
        Some(home) if Path::new(&home).is_absolute() => Ok(PathBuf::from(home)),
        Some(_) => Err("META_HARNESS_HOME must be an absolute path.".to_owned()),
        None => std::env::home_dir()
            .map(|home| home.join(".meta-harness"))
            .ok_or_else(|| "The home folder is unknown; set META_HARNESS_HOME.".to_owned()),
    }
}

#[derive(Debug, Clone)]
pub struct ServiceConfig {
    pub home: PathBuf,
    pub t3: PathBuf,
    pub relay: PathBuf,
    pub liq: PathBuf,
    pub acp_agents: Vec<AcpAgent>,
}

pub struct Trial {
    pub verify_backup: fn(&Path) -> Result<(), String>,
    pub prepared: BoxFuture<'static, Result<(), String>>,
    pub started: Box<dyn FnOnce() + Send>,
}

pub struct Service {
    pub url: String,
    pub token: String,
    host: Arc<Host>,
    shared: Arc<Shared>,
    accept: JoinHandle<()>,
    retry: JoinHandle<()>,
    stopping: tokio::sync::watch::Sender<bool>,
    connection_file: PathBuf,
}

struct Shared {
    host: Arc<Host>,
    home: PathBuf,
    agents: agents::Watchers,
    thread_sets: sets::ThreadSets,
    store: Store,
    homes: Homes,
    tools: config::Tools,
    token: String,
    stopping: tokio::sync::watch::Receiver<bool>,
    _lock: std::fs::File,
    revoked: tokio::sync::broadcast::Sender<String>,
    announced: tokio::sync::broadcast::Sender<()>,
    name: String,
    remote_bind: Option<Vec<IpAddr>>,
    remote: std::sync::Mutex<listener::Remote>,
    remote_serial: tokio::sync::Mutex<()>,
    links: Links,
    local_handshakes: Arc<tokio::sync::Semaphore>,
    remote_handshakes: Arc<tokio::sync::Semaphore>,
    detached: std::sync::Mutex<Vec<tokio::task::AbortHandle>>,
    device_calls: device_calls::DeviceCalls,
    device_threads: DeviceThreads,
    liq: PathBuf,
    followed: followed::Followed,
    listed: Mutex<ThreadLedger>,
    updates: OnceLock<Updates>,
}

pub struct Updates {
    pub installation: PathBuf,
    pub run: Box<RunUpdate>,
}

type RunUpdate =
    dyn Fn(UpdateTo, UpdateSteps) -> BoxFuture<'static, Result<(), String>> + Send + Sync;

pub type UpdateSteps = tokio::sync::mpsc::UnboundedSender<UpdateStep>;

impl Service {
    pub async fn start(config: ServiceConfig) -> Result<Self, String> {
        Self::start_with_remote(config, None).await
    }

    pub async fn start_on_trial(config: ServiceConfig, trial: Trial) -> Result<Self, String> {
        Self::start_inner(config, None, Some(trial), || Ok(())).await
    }

    pub async fn start_if(
        config: ServiceConfig,
        allowed: impl FnOnce() -> Result<(), String>,
    ) -> Result<Self, String> {
        Self::start_inner(config, None, None, allowed).await
    }

    pub async fn start_with_remote(
        config: ServiceConfig,
        remote_bind: Option<Vec<IpAddr>>,
    ) -> Result<Self, String> {
        Self::start_inner(config, remote_bind, None, || Ok(())).await
    }

    async fn start_inner(
        config: ServiceConfig,
        remote_bind: Option<Vec<IpAddr>>,
        trial: Option<Trial>,
        allowed: impl FnOnce() -> Result<(), String>,
    ) -> Result<Self, String> {
        let home = config.home;
        crate::store::create_private_dir(&home)?;
        let lock = take_lock(&home)?;
        allowed()?;
        let path = home.join("meta-harness.sqlite");
        let trial = if let Some(trial) = trial {
            (trial.verify_backup)(&home)?;
            Some((trial, crate::t3::verified(&config.t3).await?))
        } else {
            None
        };
        let t3_home = home.join("t3");
        if trial.is_none() {
            let meta = undo::retained_meta(&home, Some(&lock))?;
            if !undo::retained_t3(&home, Some(&lock))? || !meta {
                undo::note_creation(&home)?;
            }
        }
        let store = Store::open(&path)?;
        let homes = Homes::under(&home);
        let person = Arc::new(Person::of_this_process()?);
        homes.load(&store)?;
        let written = homes.write(&store.current()?.blocks, &person.codex);
        if let Err(error) = &written {
            eprintln!("meta: {error}");
        }
        store.set_reconciled(written.is_ok());
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| format!("Could not listen on the loopback: {e}"))?;
        let mut started: Box<dyn FnOnce() + Send> = Box::new(|| ());
        let binary = if let Some((trial, binary)) = trial {
            crate::t3::migrate(&binary, &t3_home).await?;
            if !undo::retained_t3(&home, None)? {
                return Err("T3 did not create statev2.sqlite during migration.".to_owned());
            }
            trial.prepared.await?;
            started = trial.started;
            binary.recheck().await?;
            binary
        } else {
            crate::t3::verified(&config.t3).await?
        };
        let managed = crate::config::tools::load(&store.db())?;
        let host = Arc::new(
            Host::start_then(
                &binary,
                &t3_home,
                &config.acp_agents,
                &managed.servers,
                started,
            )
            .await?,
        );
        let _ = std::fs::remove_file(home.join(undo::CREATING));
        let name = host.environment_name().await?.to_lowercase();
        let links = Links::new(name.clone(), &binary, t3_home);
        let device_threads = DeviceThreads::new(&home, config.relay.clone());
        let linked = hosts::clients(&store.db())?;
        let linked = linked.iter().any(|client| client.kind == ClientKind::Host);
        let noted = device_threads.renew().and_then(|()| match linked {
            true => device_threads.linked(),
            false => Ok(()),
        });
        if let Err(error) = noted {
            eprintln!("meta: {error}");
        }
        let relay = crate::relay::Relay {
            program: config.relay,
            home: home.clone(),
        };
        let tools = config::Tools::new(relay, host.sign_ins.clone()).for_person(person.clone());
        let pushed = tools.push(&store, &homes, &host.client).await;
        let failures = pushed.failure.iter().chain(&pushed.homes);
        for error in failures.chain(pushed.refused.values()) {
            eprintln!("meta: {error}");
        }
        let instances = provider_instances(
            &host.provider_instances().await?,
            &homes,
            person.claude.as_deref(),
        )?;
        host.set_provider_instances(instances).await?;

        let url = format!("ws://{}", listener.local_addr().map_err(|e| e.to_string())?);
        let token = hosts::new_token();
        let connection_file = home.join(CONNECTION_FILE);
        crate::store::write_private(
            &connection_file,
            &json!({"url": url, "token": token, "pid": std::process::id()}).to_string(),
        )?;
        let (stopping, stopped) = tokio::sync::watch::channel(false);
        let (revoked, _) = tokio::sync::broadcast::channel(REVOKED);
        let (announced, _) = tokio::sync::broadcast::channel(ANNOUNCED);
        let shared = Arc::new(Shared {
            host: host.clone(),
            home,
            agents: agents::Watchers::default(),
            thread_sets: sets::ThreadSets::default(),
            store,
            homes,
            tools,
            token: token.clone(),
            stopping: stopped,
            _lock: lock,
            revoked,
            announced,
            name,
            remote_bind,
            remote: std::sync::Mutex::new(listener::Remote::default()),
            remote_serial: tokio::sync::Mutex::default(),
            links,
            local_handshakes: Arc::new(tokio::sync::Semaphore::new(HANDSHAKES)),
            remote_handshakes: Arc::new(tokio::sync::Semaphore::new(HANDSHAKES)),
            detached: std::sync::Mutex::default(),
            device_calls: device_calls::DeviceCalls::default(),
            device_threads,
            liq: config.liq,
            followed: followed::Followed::default(),
            listed: Mutex::default(),
            updates: OnceLock::new(),
        });
        let remembered = hosts::remote_port(&shared.store.db())?;
        if let Some(port) = remembered
            && let Err(error) = listener::start(&shared, port).await
        {
            eprintln!("meta: remote access is not listening yet: {error}");
        }
        let accept = tokio::spawn(accept(
            listener,
            shared.clone(),
            Listener::Local,
            shared.stopping.clone(),
        ));
        agents::start_all(&shared);
        carry::detach(&shared, shared.followed.clone().tidy());
        carry::detach(&shared, carry::keep_unfinished(shared.clone()));
        carry::detach(&shared, agents::keep_listed(shared.clone()));
        carry::detach(&shared, sets::keep(shared.clone()));
        carry::detach(&shared, freed::keep_told(shared.clone()));
        carry::detach(&shared, carry::keep_carried(shared.clone()));
        let retrying = shared.clone();
        let retry = tokio::spawn(async move {
            tokio::join!(
                listener::retry(retrying.clone()),
                retrying.keep_tools(),
                retrying.check_versions(),
            );
        });
        Ok(Self {
            url,
            token,
            host,
            shared,
            accept,
            retry,
            stopping,
            connection_file,
        })
    }

    pub fn allow_updates(&self, updates: Updates) {
        let _ = self.shared.updates.set(updates);
    }

    pub async fn stop(self) {
        let host = self.host.clone();
        drop(self);
        host.shutdown().await;
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.accept.abort();
        self.retry.abort();
        for task in crate::util::lock(&self.shared.detached).drain(..) {
            task.abort();
        }
        self.shared.agents.stop_all();
        drop(crate::util::lock(&self.shared.remote).listening.take());
        let _ = self.stopping.send(true);
        let _ = std::fs::remove_file(&self.connection_file);
    }
}

pub(crate) struct Relay(JoinHandle<()>);

impl Relay {
    pub(crate) fn start(task: impl Future<Output = ()> + Send + 'static) -> Self {
        Self(tokio::spawn(task))
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn take_lock(home: &Path) -> Result<std::fs::File, String> {
    let path = home.join("service.lock");
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|e| format!("Could not open {}: {e}", path.display()))?;
    file.try_lock()
        .map_err(|_| format!("Another Meta-Harness service runs on {}.", home.display()))?;
    Ok(file)
}

async fn accept(
    listener: TcpListener,
    shared: Arc<Shared>,
    kind: Listener,
    ends: tokio::sync::watch::Receiver<bool>,
) {
    crate::util::accept_each(listener, move |socket| {
        let gate = match kind {
            Listener::Local => &shared.local_handshakes,
            Listener::Remote => &shared.remote_handshakes,
        };
        let slot = gate.clone().try_acquire_owned();
        let (shared, ends) = (shared.clone(), ends.clone());
        async move {
            if let Ok(slot) = slot {
                serve(shared, socket, kind, ends, slot).await;
            }
        }
    })
    .await;
}

#[allow(clippy::result_large_err)]
async fn serve(
    shared: Arc<Shared>,
    socket: TcpStream,
    listener: Listener,
    ends: tokio::sync::watch::Receiver<bool>,
    slot: tokio::sync::OwnedSemaphorePermit,
) {
    let mut client = String::new();
    let mut admission = None;
    let revocations = shared.revoked.subscribe();
    let check = |request: &Request, response: Response| -> Result<Response, ErrorResponse> {
        admission = Some(admit(&shared, listener, request)?);
        client = hosts::printable(header(request, api::CLIENT_HEADER).unwrap_or("unnamed"));
        Ok(response)
    };
    let Ok(Ok(mut socket)) = tokio::time::timeout(
        HANDSHAKE,
        tokio_tungstenite::accept_hdr_async_with_config(
            Counted::new(socket),
            check,
            Some(api::socket_config()),
        ),
    )
    .await
    else {
        return;
    };
    drop(slot);
    match admission {
        Some(Admission::Session(caller, owner)) => {
            let session = Arc::new(Session {
                shared: shared.clone(),
                client: owner.as_ref().map_or(client, |owner| owner.client.clone()),
                pairing: owner.clone().filter(|_| caller == Caller::Device),
                caller,
                projects: Mutex::default(),
                previews: preview::Previews::default(),
                viewers: browser::Viewers::default(),
            });
            let _client = shared.followed.join();
            let owner = owner.map(|owner| owner.client);
            converse(socket, session, owner, ends, revocations).await;
        }
        Some(Admission::Paired(token, access)) => {
            let answer = serde_json::to_string(&api::Pairing {
                name: shared.name.clone(),
                token: token.into(),
                access,
            })
            .expect("pairings serialize");
            let _ = socket.send(Message::Text(answer.into())).await;
            let _ = socket.close(None).await;
        }
        None => {}
    }
}

struct Running {
    task: AbortHandle,
    credit: Arc<Credit>,
    leaving: Leaving,
}

async fn converse(
    socket: tokio_tungstenite::WebSocketStream<Counted<TcpStream>>,
    session: Arc<Session>,
    owner: Option<String>,
    mut stopping: tokio::sync::watch::Receiver<bool>,
    mut revocations: tokio::sync::broadcast::Receiver<String>,
) {
    let (mut sink, mut line) = Line::split(socket);
    let (out, mut outgoing) = Outgoing::new();
    let mut tasks = tokio::task::JoinSet::new();
    let stopped = stopping.clone();
    tasks.spawn(async move {
        while let Some((message, _room)) = outgoing.recv().await {
            if *stopped.borrow() || sink.send(message).await.is_err() {
                break;
            }
        }
    });
    let mut streams: HashMap<u64, Running> = HashMap::new();
    let requests = Arc::new(tokio::sync::Semaphore::new(REQUESTS));
    loop {
        let heard = tokio::select! {
            heard = line.next() => heard,
            _ = stopping.wait_for(|stopped| *stopped) => break,
            () = revoked(&mut revocations, owner.as_deref()) => break,
            Some(_) = tasks.join_next() => continue,
        };
        let text = match heard {
            Some(Heard::Text(text)) => text,
            Some(Heard::Beat) => {
                out.ping();
                continue;
            }
            None => break,
        };
        let request = match serde_json::from_str::<api::Request>(&text) {
            Ok(request) => request,
            Err(error) => {
                let id = serde_json::from_str::<Value>(&text)
                    .ok()
                    .and_then(|v| v["id"].as_u64());
                if let Some(id) = id {
                    let Ok(permit) = requests.clone().try_acquire_owned() else {
                        break;
                    };
                    let error = format!("{}: {error}", api::UNKNOWN_REQUEST);
                    let (out, reply) = (out.clone(), frame_of(&Reply::Error { id, error }));
                    tasks.spawn(async move {
                        let _permit = permit;
                        let _ = out.send(reply).await;
                    });
                }
                continue;
            }
        };
        streams.retain(|_, stream| !stream.task.is_finished());
        match request {
            api::Request::Call { id, call } => {
                let Ok(permit) = requests.clone().try_acquire_owned() else {
                    break;
                };
                let (session, out) = (session.clone(), out.clone());
                tasks.spawn(async move {
                    let _permit = permit;
                    let reply = match session.call(*call).await {
                        Ok(ok) => Reply::Ok { id, ok },
                        Err(error) => Reply::Error { id, error },
                    };
                    let _ = out.send(frame_of(&reply)).await;
                });
            }
            api::Request::Stream { id, stream } => {
                let Ok(permit) = requests.clone().try_acquire_owned() else {
                    break;
                };
                let (session, out) = (session.clone(), out.clone());
                let (credit, leaving) = (Credit::new(), Leaving::default());
                let (given, left) = (credit.clone(), leaving.clone());
                let task = tasks.spawn(async move {
                    let _permit = permit;
                    if let Err(error) = session.stream(id, stream, &out, given, left).await {
                        let _ = out.send(frame_of(&Reply::Error { id, error })).await;
                    }
                });
                let running = Running {
                    task,
                    credit,
                    leaving,
                };
                if let Some(earlier) = streams.insert(id, running) {
                    earlier.leaving.on_purpose();
                    earlier.task.abort();
                }
            }
            api::Request::Cancel { cancel, behind } => {
                if let Some(stream) = streams.remove(&cancel) {
                    if !behind {
                        stream.leaving.on_purpose();
                    }
                    stream.task.abort();
                }
            }
            api::Request::Credit { credit: id } => {
                if let Some(stream) = streams.get(&id) {
                    stream.credit.give_back();
                }
            }
        }
    }
    tasks.shutdown().await;
}

type Unsent = (Message, OwnedSemaphorePermit);

#[derive(Clone)]
pub(crate) struct Outgoing {
    messages: mpsc::Sender<Unsent>,
    room: Arc<Semaphore>,
}

impl Outgoing {
    pub(crate) fn new() -> (Self, mpsc::Receiver<Unsent>) {
        let (messages, unsent) = mpsc::channel(OUTGOING);
        let room = Arc::new(Semaphore::new(MOST_BYTES));
        (Self { messages, room }, unsent)
    }

    async fn send(&self, message: Message) -> Result<(), ()> {
        let bytes = message.len().min(MOST_BYTES) as u32;
        let room = self.room.clone().acquire_many_owned(bytes).await;
        let unsent = (message, room.map_err(|_| ())?);
        self.messages.send(unsent).await.map_err(|_| ())
    }

    fn ping(&self) {
        if let Ok(room) = self.room.clone().try_acquire_many_owned(0) {
            let ping = Message::Ping(Vec::new().into());
            let _ = self.messages.try_send((ping, room));
        }
    }
}

fn frame_of(reply: &Reply) -> Message {
    Message::Text(
        serde_json::to_string(reply)
            .expect("replies serialize")
            .into(),
    )
}

pub(crate) async fn answer(
    out: &Outgoing,
    id: u64,
    first: Value,
    items: impl futures_util::Stream<Item = Result<Value, String>>,
) {
    let _ = out.send(frame_of(&Reply::Ok { id, ok: first })).await;
    let mut items = std::pin::pin!(items);
    while let Some(item) = items.next().await {
        let reply = match item {
            Ok(item) => Reply::Item { id, item },
            Err(error) => {
                let _ = out.send(frame_of(&Reply::Error { id, error })).await;
                return;
            }
        };
        if out.send(frame_of(&reply)).await.is_err() {
            return;
        }
    }
    let _ = out.send(frame_of(&Reply::End { id, end: () })).await;
}

fn to(value: impl Serialize) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|e| e.to_string())
}

pub(super) fn thread_items(
    events: backlog::Receiver<ThreadEvent>,
    changed: tokio::sync::broadcast::Receiver<()>,
) -> impl futures_util::Stream<Item = Result<Value, String>> + Send {
    unfold((events, changed), |(mut events, mut changed)| async move {
        tokio::select! {
            event = events.recv() => Some((to(event?), (events, changed))),
            announced = changed.recv() => match announced {
                Ok(()) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    let event = ThreadEvent { sequence: 0, event: AgentEvent::AgentChanged };
                    Some((to(event), (events, changed)))
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => None,
            },
        }
    })
}

pub(super) fn agent_announcement_items(
    changed: tokio::sync::broadcast::Receiver<()>,
) -> impl futures_util::Stream<Item = Result<Value, String>> + Send {
    unfold(changed, |mut changed| async move {
        match changed.recv().await {
            Ok(()) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                Some((Ok(Value::Null), changed))
            }
            Err(tokio::sync::broadcast::error::RecvError::Closed) => None,
        }
    })
}

fn watch_items<T: Clone + Serialize + Send + Sync + 'static>(
    watch: Watch<T>,
) -> impl futures_util::Stream<Item = Result<Value, String>> + Send {
    unfold(watch, |mut watch| async move {
        Some((to(watch.changed().await?), watch))
    })
}

struct Session {
    shared: Arc<Shared>,
    client: String,
    pairing: Option<Pairing>,
    caller: Caller,
    projects: Mutex<HashMap<String, Project>>,
    previews: preview::Previews,
    viewers: browser::Viewers,
}

impl Session {
    fn host(&self) -> &Host {
        &self.shared.host
    }

    async fn sign_out(&self, host: &Host, instance: &str) -> Result<(), String> {
        let client = self.setup_client();
        let signed_out = host.sign_out(instance, &client);
        let person = &self.shared.tools.person().codex;
        let Some((home, login)) = self.shared.homes.codex_login(instance, person) else {
            return signed_out.await;
        };
        if host.provider_instances().await?[instance]["config"]["setupMode"] == "managed" {
            return signed_out.await;
        }
        sign_out_codex(&home, &login, signed_out).await
    }

    async fn change_provider(
        &self,
        host: &Host,
        instance: &str,
        change: &crate::InstanceChange,
    ) -> Result<(), String> {
        let Shared {
            store,
            homes,
            tools,
            ..
        } = &*self.shared;
        if *change == crate::InstanceChange::UnusedHomeRead {
            let _edits = host.provider_edits().await;
            return homes.told(store, instance);
        }
        let prepare = |entry: &mut Value| homes.prepare(store, tools.person(), instance, entry);
        let changed = host.change_provider(instance, change, prepare).await;
        if matches!(
            change,
            crate::InstanceChange::Add(_) | crate::InstanceChange::Remove
        ) {
            let pushed = self.shared.push_tools().await;
            if let Some(error) = pushed.homes {
                eprintln!("meta: {error}");
            }
        }
        changed?;
        if *change != crate::InstanceChange::Remove {
            return Ok(());
        }
        homes.left_by(instance).map_or(Ok(()), |left| {
            Err(format!("The provider {instance} is removed, but {left}"))
        })
    }

    async fn provider_statuses(&self, host: &Host) -> Result<Vec<crate::ProviderStatus>, String> {
        let Shared { homes, tools, .. } = &*self.shared;
        let own_login = |instance: &str| homes.own_login(instance, tools.person());
        let mut statuses = host.provider_statuses(own_login).await?;
        tools.look_soon();
        for status in &mut statuses {
            status.unused_home = homes.unused(&status.instance);
        }
        Ok(statuses)
    }

    fn device(&self) -> Result<&Pairing, String> {
        let pairing = self.pairing.as_ref();
        pairing.ok_or_else(|| "Only a paired device can take the calls of a thread.".to_owned())
    }

    fn setup_client(&self) -> crate::SetupClient {
        crate::SetupClient {
            name: self.client.clone(),
            same_machine: self.caller == Caller::Local,
        }
    }

    async fn project(&self, root: &str) -> Result<Project, String> {
        let mut projects = self.projects.lock().await;
        if let Some(project) = projects.get(root) {
            return Ok(project.clone());
        }
        let project = self.host().project(Path::new(root)).await?;
        projects.insert(root.to_owned(), project.clone());
        Ok(project)
    }

    async fn thread(&self, root: &str, id: &str) -> Result<Thread, String> {
        let project = self.project(root).await?;
        let followed = &self.shared.followed;
        followed.thread(project.root(), id, project.open(id)).await
    }

    async fn watch(
        &self,
        root: &str,
        id: &str,
        leaving: Leaving,
    ) -> Result<(Thread, Watching), String> {
        let project = self.project(root).await?;
        let followed = &self.shared.followed;
        followed
            .watch(project.root(), id, leaving, project.open(id))
            .await
    }

    async fn git(&self, checkout: &Checkout) -> Result<crate::Git, String> {
        Ok(match checkout {
            Checkout::Project(root) => self.host().git(root),
            Checkout::Thread { root, id } => self.thread(root, id).await?.git(),
            Checkout::Repository {
                root,
                id,
                repository,
            } => self.thread(root, id).await?.repository_git(repository)?,
        })
    }

    async fn call(&self, call: Call) -> Result<Value, String> {
        if !self.caller.answers(&call) {
            return Err(REFUSED_CALL.to_owned());
        }
        match call {
            Call::Host(call) => self.host_call(call).await,
            Call::Project { root, call } => self.project_call(&root, call).await,
            Call::Thread { root, id, call } => self.thread_request(&root, &id, call).await,
            Call::Git { checkout, call } => {
                calls::git_call(&self.git(&checkout).await?, call).await
            }
            Call::Config(call) => config::call(&self.shared, &self.client, call).await,
            Call::Agents(call) => {
                sets::before(&self.shared, calls::of_agent(&call)).await?;
                agents::call(&self.shared, call).await
            }
            Call::Remote(call) => listener::call(&self.shared, call).await,
            Call::Invite { kind, access } => to(hosts::invite(
                &self.shared.store.db(),
                kind,
                access,
                now_ms(),
            )?),
            Call::Hosts(call) => self.hosts_call(call).await,
            Call::WriteToDeviceLine { connection, data } => {
                let device = self.pairing.as_ref();
                let written = self.shared.device_calls.write(device, &connection, &data);
                to(written.await?)
            }
        }
    }

    async fn arrived(&self, id: &str) -> Result<(String, Thread), String> {
        let shared = &self.shared;
        if self.caller.access() == Access::ReadOnly {
            return Err(REFUSED_CALL.to_owned());
        }
        let root = self
            .host()
            .listed()
            .await?
            .into_iter()
            .find(|listed| listed.thread.id == id)
            .map(|listed| listed.root)
            .ok_or("The thread moved here is not listed.")?;
        let handle = self.thread(&root, id).await?;
        let paired = hosts::requested_t3_label(&shared.store.db(), &self.client)?;
        let arrived = paired.is_some_and(|label| {
            handle.link_origin_label().as_deref()
                == Some(hosts::link_session_label(&label).as_str())
        });
        if !arrived {
            return Err(
                "This thread did not arrive from the linked environment that paired this host."
                    .to_owned(),
            );
        }
        let held = match handle.link_origin_session() {
            Some(session) => {
                shared
                    .links
                    .holds_session(&shared.store, &self.client, &session)
                    .await?
            }
            None => false,
        };
        if !held {
            return Err(
                "This thread did not arrive through this host's own T3 session.".to_owned(),
            );
        }
        Ok((root, handle))
    }

    async fn hosts_call(&self, call: HostsCall) -> Result<Value, String> {
        let shared = &self.shared;
        match call {
            HostsCall::T3Pairing { label } => {
                shared.device_threads.linked()?;
                let host = matches!(self.caller, Caller::Host(_)).then_some(self.client.as_str());
                let environment = self.host().environment_id().await?;
                let url = self.host().peer_url().await?;
                to(shared
                    .links
                    .pairing_code(
                        &shared.store,
                        host,
                        &label,
                        self.caller.access(),
                        url,
                        environment,
                    )
                    .await?)
            }
            HostsCall::Carry { thread, carry } => {
                let (root, handle) = self.arrived(&thread).await?;
                adoption::adopt(shared, &root, &handle, *carry, self.caller.access()).await?;
                carry::onward(shared, &thread);
                to(())
            }
            HostsCall::CarryTools { thread, tools } => {
                let (_, handle) = self.arrived(&thread).await?;
                {
                    let _serial = shared.agents.serial.lock().await;
                    sets::arrive(shared, &handle, tools, false).await?;
                }
                carry::onward(shared, &thread);
                to(())
            }
            HostsCall::Adopted { thread, handoff } => {
                let (_, handle) = self.arrived(&thread).await?;
                to(adoption::adopted(shared, &handle, &handoff).await?)
            }
            HostsCall::FreeDeviceCalls(thread) => {
                self.arrived(&thread).await?;
                to(shared.device_threads.free(&thread)?)
            }
            HostsCall::HoldsLimits => to(sets::limits_hold(shared)?),
            HostsCall::Revoke(name) => {
                let had_client = shared.links.revoke(&shared.store, &name).await?;
                let _ = shared.revoked.send(name.clone());
                if had_client {
                    to(())
                } else {
                    Err(format!("There is no client named {name}."))
                }
            }
            HostsCall::Add {
                address,
                code,
                access,
            } => {
                let label = shared.host.environment_name().await?;
                to(shared
                    .links
                    .add(&shared.store, &address, &code, access, &label)
                    .await?)
            }
            HostsCall::List => to(shared.links.list(&shared.store).await?),
            HostsCall::Remove(name) => to(shared.links.remove(&shared.store, &name).await?),
        }
    }

    async fn host_call(&self, call: HostCall) -> Result<Value, String> {
        let host = self.host();
        sets::before(&self.shared, calls::on_host(&call)).await?;
        match call {
            HostCall::Status => to(api::Status {
                t3_version: crate::t3_version().to_owned(),
                pid: std::process::id(),
                revision: self.shared.store.current()?.revision,
                reconciled: self.shared.store.reconciled()
                    && self.shared.tools.outcome().landed_everywhere(),
                liq: self
                    .shared
                    .liq
                    .is_file()
                    .then(|| self.shared.liq.to_string_lossy().into_owned()),
            }),
            HostCall::Providers => to(host.providers().await?),
            HostCall::EnvironmentName => to(host.environment_name().await?),
            HostCall::EnvironmentMachine => to(host.environment_machine().await?),
            HostCall::Editors => to(host.editors().await?),
            HostCall::EnvironmentId => to(host.environment_id().await?),
            HostCall::UnfinishedMoves => to(carry::unfinished(&self.shared)?),
            HostCall::FinishMove(thread) => to(carry::finish(&self.shared, &thread)?),
            HostCall::Projects => to(host.projects().await?),
            HostCall::GitProjects => to(host.git_projects().await?),
            HostCall::GitHubStatus => to(host.github_status().await?),
            HostCall::GitHubAccounts => to(host.github_accounts().await?),
            HostCall::SetGitHubAccount(rule) => to(host.set_github_account(&rule).await?),
            HostCall::SetGitHubHost { host: name, on } => {
                to(host.set_github_host(&name, on).await?)
            }
            HostCall::LookupRepository { repository } => {
                to(host.lookup_repository(&repository).await?)
            }
            HostCall::ThreadsSince(since) => {
                let mut listed = self.shared.listed.lock().await;
                let mut threads = host.threads().await?;
                self.shared.thread_sets.mark(&mut threads);
                to(listed.news(threads, since.as_deref()))
            }
            HostCall::SearchThreads { query } => to(host.search_threads(&query).await?),
            HostCall::CloneProject { remote_url, path } => {
                to(host.clone_project(&remote_url, &path).await?)
            }
            HostCall::AddProject { root } => to(host.add_project(&root).await?),
            HostCall::UploadAttachment {
                kind,
                name,
                mime_type,
                data,
            } => {
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(data)
                    .map_err(|_| "The attachment's bytes are not base64.".to_owned())?;
                to(host
                    .upload_attachment(kind, &name, &mime_type, &bytes)
                    .await?)
            }
            HostCall::DiscardAttachment(id) => to(host.discard_attachment(&id).await?),
            HostCall::StorePastedKey { thread, value } => {
                to(host.store_pasted_key(&thread, &value).await?)
            }
            HostCall::TextGenerationModel => to(host.text_generation_model().await?),
            HostCall::SetTextGenerationModel(choice) => {
                to(host.set_text_generation_model(&choice).await?)
            }
            HostCall::SourceControlWriterModel => to(host.source_control_writer_model().await?),
            HostCall::FallbackModel => to(host.fallback_model().await?),
            HostCall::SetFallbackModel(choice) => {
                to(host.set_fallback_model(choice.as_ref()).await?)
            }
            HostCall::ModelFallback { wanted, root } => {
                to(host.model_fallback(&wanted, root.as_deref()).await?)
            }
            HostCall::SetSourceControlWriterModel(choice) => to(host
                .set_source_control_writer_model(choice.as_ref())
                .await?),
            HostCall::Favorites => to(host.favorites().await?),
            HostCall::SetFavorites(favorites) => to(host.set_favorites(&favorites).await?),
            HostCall::HostSettings => to(host.host_settings().await?),
            HostCall::UpdateHostSettings(patch) => to(host.update_host_settings(&patch).await?),
            HostCall::ProjectSettings { root } => to(host.project_settings(&root).await?),
            HostCall::UpdateProjectSettings { root, patch } => {
                to(host.update_project_settings(&root, &patch).await?)
            }
            HostCall::ProviderStatuses => to(self.provider_statuses(host).await?),
            HostCall::UpdateProvider(instance) => to(host.update_provider(&instance).await?),
            HostCall::ChangeProvider { instance, change } => {
                to(self.change_provider(host, &instance, &change).await?)
            }
            HostCall::InstallProvider(instance) => to(host.install_provider(&instance).await?),
            HostCall::CancelInstall {
                instance,
                operation,
            } => to(host.cancel_install(&instance, &operation).await?),
            HostCall::StartSignIn { instance, method } => to(self
                .shared
                .start_sign_in(&instance, method.as_deref(), &self.setup_client())
                .await?),
            HostCall::AcceptSignIn {
                instance,
                flow,
                step,
            } => to(host
                .accept_sign_in(&instance, &flow, &step, &self.setup_client())
                .await?),
            HostCall::FinishSignIn { instance, code } => to(host
                .finish_sign_in(&instance, &code, &self.setup_client())
                .await?),
            HostCall::CancelSignIn { instance, flow } => to(host
                .cancel_sign_in(&instance, &flow, &self.setup_client())
                .await?),
            HostCall::SignOut(instance) => to(self.sign_out(host, &instance).await?),
            HostCall::ForceStop(thread) => to(host.force_stop(&thread).await?),
            HostCall::ChangeTask { id, change } => {
                agents::change_task(&self.shared, &id, change).await
            }
            HostCall::AddTask(task) => agents::add_task(&self.shared, &task).await,
            HostCall::TaskProjects => to(host.task_projects().await?),
            HostCall::TaskWebhook(id) => to(host.task_webhook(&id).await?),
            HostCall::RenewTaskWebhook(id) => to(host.renew_task_webhook(&id).await?),
            HostCall::TaskDeliveries(id) => to(host.task_deliveries(&id).await?),
            HostCall::TaskRequest { id, delivery } => to(host.task_request(&id, &delivery).await?),
            HostCall::ToolApprovals => to(host.tool_approvals().await?),
            HostCall::RevokeToolApprovals(approvals) => {
                to(host.revoke_tool_approvals(&approvals).await?)
            }
            HostCall::RefreshProvider(instance) => to(host.refresh_provider(&instance).await?),
            HostCall::Usage { period, how } => to(host.usage(&period, how).await?),
            HostCall::UsageLimits { fresh } => to(host.usage_limits(fresh).await?),
            HostCall::UsagePrices => to(host.usage_prices().await?),
            HostCall::SetUsagePrices(changes) => to(host.set_usage_prices(&changes).await?),
            HostCall::SetUsageAccess {
                instance,
                allowed,
                how,
            } => to(host.set_usage_access(&instance, allowed, how).await?),
            HostCall::UseResetCredit {
                instance,
                credit_id,
                source,
            } => to(host
                .use_reset_credit(&instance, credit_id.as_deref(), source.as_deref())
                .await?),
            HostCall::LimitSources => to(host.limit_sources().await?),
            HostCall::AddLimitSource(source) => to(host.add_limit_source(&source).await?),
            HostCall::RemoveLimitSource(id) => to(host.remove_limit_source(&id).await?),
            HostCall::Workflows => to(host.workflow_runs().await?),
            HostCall::WorkflowRun(run_id) => to(host.workflow_run(&run_id).await?),
            HostCall::AnswerWorkflow {
                run_id,
                name,
                choice,
                reason,
            } => to(host
                .answer_workflow(&run_id, &name, &choice, reason.as_deref())
                .await?),
            HostCall::ResumeWorkflow(run_id) => to(host.resume_workflow(&run_id).await?),
            HostCall::CancelWorkflow(run_id) => to(host.cancel_workflow(&run_id).await?),
            HostCall::WorkflowDefinitions => to(host.workflow_definitions().await?),
            HostCall::SaveWorkflowDefinition { name, source } => {
                to(host.save_workflow_definition(&name, &source).await?)
            }
            HostCall::DeleteWorkflowDefinition(name) => {
                to(host.delete_workflow_definition(&name).await?)
            }
            HostCall::Catalog {
                cwd,
                instance,
                set,
                changes,
            } => {
                let tools = sets::chosen(&self.shared, &set, changes)?;
                to(host.catalog(&cwd, &instance, &tools).await?)
            }
        }
    }

    async fn project_call(&self, root: &str, call: ProjectCall) -> Result<Value, String> {
        let project = self.project(root).await?;
        sets::before(&self.shared, calls::in_project(&call)).await?;
        match call {
            ProjectCall::Threads => to(project.threads().await?),
            ProjectCall::Find => to(()),
            ProjectCall::Start(start) => {
                let device = match start.device_calls {
                    true => Some(self.device()?.clone()),
                    false => None,
                };
                let (id, thread) = sets::start(&self.shared, &project, start, device).await?;
                if let Some(thread) = thread {
                    self.shared.followed.keep(thread, |_| ());
                }
                to(id)
            }
            ProjectCall::Open(id) => {
                self.shared.followed.forget_ended(&id);
                to(self.thread(root, &id).await.map(|_| ())?)
            }
            ProjectCall::OnlyThreadInWorktree(thread) => {
                to(project.only_thread_in_worktree(&thread).await?)
            }
            ProjectCall::Delete { thread, worktree } => {
                self.shared.settle_device_calls(&thread.id).await;
                let _turn = self.shared.followed.turn(&thread.id).await;
                carry::look(&self.shared).await?;
                project.delete(&thread, worktree).await?;
                self.shared.followed.forget(&thread.id);
                to(sets::removed(&self.shared.store, &thread.id)?)
            }
            ProjectCall::DeleteUnused(thread) => {
                self.shared.settle_device_calls(&thread).await;
                let _turn = self.shared.followed.turn(&thread).await;
                let deleted = project.delete_unused(&thread).await?;
                if deleted {
                    self.shared.followed.forget(&thread);
                    sets::removed(&self.shared.store, &thread)?;
                }
                to(deleted)
            }
            ProjectCall::Archive { thread, archived } => {
                to(project.archive(&thread, archived).await?)
            }
            ProjectCall::Rename { thread, title } => to(project.rename(&thread, &title).await?),
            ProjectCall::Change { thread, change } => to(project.change(&thread, &change).await?),
            ProjectCall::MoveThread { thread, root } => {
                to(project.move_thread(&thread, root.as_deref()).await?)
            }
        }
    }

    async fn thread_request(
        &self,
        root: &str,
        id: &str,
        call: ThreadCall,
    ) -> Result<Value, String> {
        let thread = self.thread(root, id).await?;
        sets::before(&self.shared, calls::in_thread(&thread, &call)).await?;
        match call {
            ThreadCall::HandoffStart {
                environment_id,
                project_id,
                request,
            } => {
                carry::may_move(&self.shared, &thread, &environment_id).await?;
                let (project, request) = (project_id.as_deref(), request.as_deref());
                to(thread
                    .handoff_start(&environment_id, project, request)
                    .await?)
            }
            ThreadCall::PreviewOpen(port) => {
                self.previews.open(root, id, port)?;
                to(())
            }
            ThreadCall::PreviewWrite { connection, data } => {
                let input = self.previews.input(root, id, &connection)?;
                let bytes = preview::decode(&data)?;
                if bytes.len() > crate::api::PREVIEW_WRITE {
                    return Err("A preview write is larger than the limit.".to_owned());
                }
                input
                    .send(bytes)
                    .await
                    .map_err(|_| "This preview connection is closed.".to_owned())?;
                to(())
            }
            ThreadCall::PreviewClose => {
                self.previews.close(root, id);
                to(())
            }
            ThreadCall::BrowserInput {
                connection,
                message,
            } => to(self
                .viewers
                .input(root, id, &connection)?
                .send(&message)
                .await?),
            ThreadCall::Snapshot { reach } => {
                let snapshot = thread.snapshot_through(&reach).await?;
                sets::described(&self.shared, &thread, snapshot).await
            }
            ThreadCall::Earlier(cursor) => sets::page(&self.shared, &thread, &cursor).await,
            ThreadCall::Requests => to(thread.requests()),
            ThreadCall::Fork { turn, thread: id } => {
                let id = thread.fork(turn, id).await?;
                sets::branched(&self.shared, &thread, id, self.pairing.clone()).await
            }
            ThreadCall::SideChat(id) => {
                let id = thread.side_chat(id).await?;
                sets::branched(&self.shared, &thread, id, self.pairing.clone()).await
            }
            ThreadCall::SetTools {
                set,
                changes,
                turned,
            } => to(sets::switch(&self.shared, &thread, &set, changes, &turned).await?),
            ThreadCall::SetAutomationEnabled { ref id, enabled } => {
                let change = (id.clone(), "enabled", enabled.into());
                agents::change_automation(&self.shared, &thread, call, change).await
            }
            ThreadCall::SetAutomationDelivery { ref id, delivery } => {
                let change = (id.clone(), "sendMode", delivery.mode().into());
                agents::change_automation(&self.shared, &thread, call, change).await
            }
            call => calls::thread_call(&thread, call).await,
        }
    }

    async fn stream(
        &self,
        id: u64,
        stream: Stream,
        out: &Outgoing,
        credit: Arc<Credit>,
        leaving: Leaving,
    ) -> Result<(), String> {
        if !self.caller.streams() {
            return Err(REFUSED_CALL.to_owned());
        }
        match stream {
            Stream::Subscribe {
                root,
                id: thread,
                reach,
            } => {
                let (followed, _watching) = self.watch(&root, &thread, leaving).await?;
                let (snapshot, events) = followed.subscribe_through(&reach).await?;
                let items = thread_items(events, self.shared.announced.subscribe());
                let snapshot = sets::described(&self.shared, &followed, snapshot).await?;
                drop(followed);
                answer(out, id, snapshot, items).await;
            }
            Stream::Resume {
                root,
                id: thread,
                since,
                reach,
            } => {
                let (followed, _watching) = self.watch(&root, &thread, leaving).await?;
                let (resumed, events) = followed.resume_through(&since, &reach).await?;
                let items = thread_items(events, self.shared.announced.subscribe());
                let resumed = match resumed {
                    Resumed::Missed { .. } => to(resumed)?,
                    Resumed::Snapshot(snapshot) => {
                        let snapshot = sets::described(&self.shared, &followed, *snapshot).await?;
                        json!({"snapshot": snapshot})
                    }
                };
                drop(followed);
                answer(out, id, resumed, items).await;
            }
            Stream::AgentAnnouncements => {
                let items = agent_announcement_items(self.shared.announced.subscribe());
                answer(out, id, Value::Null, items).await;
            }
            Stream::ThreadChanges => {
                let changes = self.host().thread_changes().await?;
                answer(out, id, Value::Null, watch_items(changes)).await;
            }
            Stream::HostNotices => {
                let watch = self.host().notices().await?;
                answer(out, id, to(watch.current())?, watch_items(watch)).await;
            }
            Stream::ProviderSetup(instance) => {
                let client = self.setup_client();
                let watch = self.host().provider_setup(&instance, &client).await?;
                answer(out, id, to(watch.current())?, watch_items(watch)).await;
            }
            Stream::ScheduledTasks => {
                let watch = self.host().watch_scheduled_tasks().await?;
                answer(out, id, to(watch.current())?, watch_items(watch)).await;
            }
            Stream::Servers { root, id: thread } => {
                let watch = self.thread(&root, &thread).await?.servers().await?;
                answer(out, id, to(watch.current())?, watch_items(watch)).await;
            }
            Stream::Automations { root, id: thread } => {
                let watch = self.thread(&root, &thread).await?.automations().await?;
                answer(out, id, to(watch.current())?, watch_items(watch)).await;
            }
            Stream::LineageChanges { root, id: thread } => {
                let (followed, _watching) = self.watch(&root, &thread, leaving).await?;
                let changes = followed.lineage_changes().await?;
                drop(followed);
                answer(out, id, Value::Null, watch_items(changes)).await;
            }
            Stream::GitWatch(checkout) => {
                let statuses = self.git(&checkout).await?.watch().await?;
                let items = unfold(statuses, |mut statuses| async move {
                    Some((to(statuses.recv().await?), statuses))
                });
                answer(out, id, Value::Null, items).await;
            }
            Stream::GitRun { checkout, request } => {
                let progress = self.git(&checkout).await?.run(request).await?;
                let items = unfold(progress, |mut progress| async move {
                    Some((to(progress.recv().await?), progress))
                });
                answer(out, id, Value::Null, items).await;
            }
            Stream::Preview {
                root,
                id: thread,
                connection,
                port,
            } => {
                let admitted = self.previews.admit(&root, &thread, &connection, port)?;
                let socket = self
                    .thread(&root, &thread)
                    .await?
                    .preview_tunnel(port)
                    .await?;
                let (items, relayed) = Credited::new(credit);
                let _relay = Relay::start(preview::pump(socket, admitted, items));
                answer(out, id, Value::Null, relayed).await;
            }
            Stream::DeviceCalls => {
                let listening = self.shared.device_calls.listen(self.device()?);
                let items = unfold(listening, |mut listening| async move {
                    Some((to(listening.next().await?), listening))
                });
                answer(out, id, Value::Null, items).await;
            }
            Stream::TakeDeviceCall(connection) => {
                let line = self.shared.device_calls.take(self.device()?, &connection)?;
                let (items, relayed) = Credited::new(credit);
                let _relay = Relay::start(line.pass(items));
                answer(out, id, Value::Null, relayed).await;
            }
            Stream::CallDevice(thread) => {
                if self.caller != Caller::Local {
                    return Err(REFUSED_CALL.to_owned());
                }
                let called = self.shared.call_device(&thread).await?;
                let (items, relayed) = Credited::new(credit);
                let first = to(called.as_ref().map(device_calls::Line::connection))?;
                let _relay = called.ok().map(|line| Relay::start(line.pass(items)));
                answer(out, id, first, relayed).await;
            }
            Stream::Update(to_version) => {
                if self.caller != Caller::Local {
                    return Err(REFUSED_CALL.to_owned());
                }
                let updates = self.shared.updates.get().ok_or(NO_UPDATES)?;
                let (steps, taken) = tokio::sync::mpsc::unbounded_channel();
                let work = (updates.run)(to_version, steps.clone());
                let _work = Relay::start(async move {
                    if let Err(reason) = work.await {
                        let _ = steps.send(UpdateStep::Refused(reason));
                    }
                });
                let items = unfold(taken, |mut taken| async move {
                    Some((to(taken.recv().await?), taken))
                });
                answer(out, id, to(&updates.installation)?, items).await;
            }
            Stream::BrowserTabs { root, id: thread } => {
                let watch = self.thread(&root, &thread).await?.browser_tabs().await?;
                answer(out, id, to(watch.current())?, watch_items(watch)).await;
            }
            Stream::BrowserView {
                root,
                id: thread,
                connection,
                tab,
                width,
                height,
            } => {
                let admitted = self.viewers.admit(&root, &thread, &connection)?;
                let socket = self
                    .thread(&root, &thread)
                    .await?
                    .browser_view(&tab, width, height)
                    .await?;
                let (items, relayed) = Credited::new(credit);
                let _relay = Relay::start(browser::pump(socket, admitted, items));
                answer(out, id, Value::Null, relayed).await;
            }
            Stream::Terminal {
                root,
                id: thread,
                terminal,
                cols,
                rows,
            } => {
                let events = self
                    .thread(&root, &thread)
                    .await?
                    .terminal_events(&terminal, cols, rows)
                    .await?;
                let items = unfold(events, |mut events| async move {
                    match events.recv().await {
                        Ok(Some(event)) => Some((to(event), events)),
                        Ok(None) => None,
                        Err(error) => Some((Err(error), events)),
                    }
                });
                answer(out, id, Value::Null, items).await;
            }
            Stream::LinkedThread {
                root,
                id: thread,
                environment,
                thread: linked,
                through,
            } => {
                let (followed, _watching) = self.watch(&root, &thread, leaving).await?;
                let frames = followed.linked_thread(&environment, &linked, through)?;
                drop(followed);
                let items = unfold(Some(frames), |frames| async move {
                    let mut frames = frames?;
                    match frames.recv().await {
                        Some(frame) => Some((to(frame), Some(frames))),
                        None => Some((Err("T3 closed the connection".to_owned()), None)),
                    }
                });
                answer(out, id, Value::Null, items).await;
            }
            Stream::CommandOutput {
                root,
                id: thread,
                item,
            } => {
                let output = self
                    .thread(&root, &thread)
                    .await?
                    .command_output(item)
                    .await?;
                let items = unfold(Some(output), |output| async move {
                    let mut output = output?;
                    match output.recv().await {
                        Ok(frame) => Some((to(frame?), Some(output))),
                        Err(error) => Some((Err(error), None)),
                    }
                });
                answer(out, id, Value::Null, items).await;
            }
        }
        Ok(())
    }
}

type Item = Result<Value, String>;

pub(crate) struct Credit {
    free: Semaphore,
    delivered: AtomicUsize,
}

impl Credit {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            free: Semaphore::new(api::PREVIEW_QUEUE),
            delivered: AtomicUsize::new(0),
        })
    }

    pub(crate) fn give_back(&self) {
        let returned = self
            .delivered
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
                count.checked_sub(1)
            });
        if returned.is_ok() {
            self.free.add_permits(1);
        }
    }
}

pub(crate) struct Credited {
    items: mpsc::Sender<Item>,
    credit: Arc<Credit>,
}

impl Credited {
    pub(crate) fn new(credit: Arc<Credit>) -> (Self, BoxStream<'static, Item>) {
        let (items, queued) = mpsc::channel(api::PREVIEW_QUEUE);
        let relayed = unfold(
            (queued, credit.clone()),
            |(mut queued, credit)| async move {
                let item = queued.recv().await?;
                credit.delivered.fetch_add(1, Ordering::Relaxed);
                Some((item, (queued, credit)))
            },
        );
        (Self { items, credit }, relayed.boxed())
    }

    async fn send(&self, item: Item) -> Result<(), ()> {
        self.credit.free.acquire().await.map_err(|_| ())?.forget();
        self.items.send(item).await.map_err(|_| ())
    }
}
