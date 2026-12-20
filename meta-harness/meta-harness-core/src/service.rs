use std::collections::HashMap;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine as _;
use futures_util::stream::unfold;
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex, Semaphore, mpsc};
use tokio::task::{AbortHandle, JoinHandle};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};

mod admit;
pub(crate) mod agents;
mod browser;
pub(crate) mod carry;
pub(crate) mod listener;
mod preview;

use crate::api::{
    self, Call, Checkout, ConfigCall, GitCall, HostCall, HostsCall, ProjectCall, Reply, Stream,
    ThreadCall,
};
use crate::config::{Homes, Proposed, provider_instances};
use crate::hosts::{self, Access, Links};
use crate::store::{Store, now_ms};

use crate::util::IDLE;
use crate::{AcpAgent, AgentEvent, Host, HostConfig, Project, Thread, ThreadEvent, Watch};
use admit::{Admission, Caller, Listener, admit, header, revoked};

pub const CONNECTION_FILE: &str = "connection.json";

const OUTGOING: usize = 256;

const FOLLOWED: usize = 32;

const HANDSHAKES: usize = 32;

const HANDSHAKE: std::time::Duration = std::time::Duration::from_secs(10);

const REQUESTS: usize = 256;

const REFUSED_CALL: &str = "This client may not make that call.";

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
    pub acp_agents: Vec<AcpAgent>,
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
    store: Store,
    homes: Homes,
    person_codex: PathBuf,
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
}

impl Service {
    pub async fn start(config: ServiceConfig) -> Result<Self, String> {
        Self::start_with_remote(config, None).await
    }

    pub async fn start_with_remote(
        config: ServiceConfig,
        remote_bind: Option<Vec<IpAddr>>,
    ) -> Result<Self, String> {
        create_private_dir(&config.home)?;
        let lock = take_lock(&config.home)?;
        let store = Store::open(&config.home.join("meta-harness.sqlite"))?;
        let homes = Homes::under(&config.home);
        let person_codex = std::env::var_os("CODEX_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::home_dir().map(|h| h.join(".codex")))
            .ok_or("The home folder is unknown.")?;
        let written = homes.write(&store.current()?.blocks, &store.values()?, &person_codex);
        if let Err(error) = &written {
            eprintln!("meta: {error}");
        }
        store.set_reconciled(written.is_ok());
        let t3_home = config.home.join("t3");
        let (links_t3, links_home) = (config.t3.clone(), t3_home.clone());
        let host = Arc::new(
            Host::start(HostConfig {
                binary: config.t3.clone(),
                home: t3_home.clone(),
                acp_agents: config.acp_agents,
            })
            .await?,
        );
        let name = host.environment_name().await?.to_lowercase();
        let links = Links::new(name.clone(), links_t3, links_home);
        let claude_dir = std::env::var("CLAUDE_CONFIG_DIR").ok();
        let instances = provider_instances(
            &host.provider_instances().await?,
            &homes,
            claude_dir.as_deref(),
        )?;
        host.set_provider_instances(instances).await?;

        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| format!("Could not listen on the loopback: {e}"))?;
        let url = format!("ws://{}", listener.local_addr().map_err(|e| e.to_string())?);
        let token = hosts::new_token();
        let connection_file = config.home.join(CONNECTION_FILE);
        write_private(
            &connection_file,
            &json!({"url": url, "token": token, "pid": std::process::id()}).to_string(),
        )?;
        let (stopping, stopped) = tokio::sync::watch::channel(false);
        let (revoked, _) = tokio::sync::broadcast::channel(REVOKED);
        let (announced, _) = tokio::sync::broadcast::channel(ANNOUNCED);
        let shared = Arc::new(Shared {
            host: host.clone(),
            home: config.home.clone(),
            agents: agents::Watchers::default(),
            store,
            homes,
            person_codex,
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
        carry::resume(&shared);
        let retry = tokio::spawn(listener::retry(shared.clone()));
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

pub(crate) fn create_private_dir(path: &Path) -> Result<(), String> {
    std::fs::create_dir_all(path)
        .map_err(|e| format!("Could not create {}: {e}", path.display()))?;
    crate::platform::owner_only(path, true)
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

pub(crate) fn write_private(path: &Path, text: &str) -> Result<(), String> {
    crate::platform::write_atomic(path, text.as_bytes(), true)
        .map_err(|e| format!("Could not write {}: {e}", path.display()))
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
        tokio_tungstenite::accept_hdr_async_with_config(socket, check, Some(api::socket_config())),
    )
    .await
    else {
        return;
    };
    drop(slot);
    match admission {
        Some(Admission::Session(caller, owner)) => {
            let session = Arc::new(Session {
                shared,
                client: owner.clone().unwrap_or(client),
                caller,
                projects: Mutex::default(),
                threads: Mutex::default(),
                previews: preview::Previews::default(),
                viewers: browser::Viewers::default(),
            });
            converse(socket, session, owner, ends, revocations).await;
        }
        Some(Admission::Paired(token, access)) => {
            let answer = serde_json::to_string(&api::Pairing {
                name: shared.name.clone(),
                token,
                access,
            })
            .expect("pairings serialize");
            let _ = socket.send(Message::Text(answer.into())).await;
            let _ = socket.close(None).await;
        }
        None => {}
    }
}

async fn converse(
    socket: tokio_tungstenite::WebSocketStream<TcpStream>,
    session: Arc<Session>,
    owner: Option<String>,
    mut stopping: tokio::sync::watch::Receiver<bool>,
    mut revocations: tokio::sync::broadcast::Receiver<String>,
) {
    let (mut sink, mut frames) = socket.split();
    let (out, mut outgoing) = mpsc::channel::<Message>(OUTGOING);
    let mut tasks = tokio::task::JoinSet::new();
    tasks.spawn(async move {
        while let Some(message) = outgoing.recv().await {
            if sink.send(message).await.is_err() {
                break;
            }
        }
    });
    let mut streams: HashMap<u64, AbortHandle> = HashMap::new();
    let mut credits: HashMap<u64, Arc<Semaphore>> = HashMap::new();
    let requests = Arc::new(tokio::sync::Semaphore::new(REQUESTS));
    let mut ping = crate::util::pings();
    let mut heard = tokio::time::Instant::now();
    loop {
        let frame = tokio::select! {
            frame = frames.next() => Some(frame),
            _ = stopping.wait_for(|stopped| *stopped) => break,
            () = revoked(&mut revocations, owner.as_deref()) => break,
            Some(_) = tasks.join_next() => continue,
            _ = ping.tick() => None,
        };
        let Some(frame) = frame else {
            if heard.elapsed() > IDLE {
                break;
            }
            let _ = out.try_send(Message::Ping(Vec::new().into()));
            continue;
        };
        let Some(Ok(frame)) = frame else { break };
        heard = tokio::time::Instant::now();
        let Message::Text(text) = frame else { continue };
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
        streams.retain(|_, task| !task.is_finished());
        credits.retain(|id, _| streams.contains_key(id));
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
                let credit = Arc::new(Semaphore::new(api::PREVIEW_QUEUE));
                credits.insert(id, credit.clone());
                let task = tasks.spawn(async move {
                    let _permit = permit;
                    if let Err(error) = session.stream(id, stream, &out, credit).await {
                        let _ = out.send(frame_of(&Reply::Error { id, error })).await;
                    }
                });
                if let Some(earlier) = streams.insert(id, task) {
                    earlier.abort();
                }
            }
            api::Request::Cancel { cancel } => {
                if let Some(task) = streams.remove(&cancel) {
                    task.abort();
                }
            }
            api::Request::Credit { credit: id } => {
                if let Some(credit) = credits.get(&id) {
                    credit.add_permits(1);
                }
            }
        }
    }
    tasks.abort_all();
}

fn frame_of(reply: &Reply) -> Message {
    Message::Text(
        serde_json::to_string(reply)
            .expect("replies serialize")
            .into(),
    )
}

pub(crate) async fn answer(
    out: &mpsc::Sender<Message>,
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
    events: mpsc::Receiver<ThreadEvent>,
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
    caller: Caller,
    projects: Mutex<HashMap<String, Project>>,
    threads: Mutex<Vec<(String, Thread)>>,
    previews: preview::Previews,
    viewers: browser::Viewers,
}

impl Session {
    fn host(&self) -> &Host {
        &self.shared.host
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
        {
            let mut threads = self.threads.lock().await;
            if let Some(at) = threads
                .iter()
                .position(|(known, thread)| known == id && project.holds(thread))
            {
                let entry = threads.remove(at);
                let thread = entry.1.clone();
                threads.push(entry);
                return Ok(thread);
            }
        }
        let thread = project.open(id).await?;
        self.keep(thread.clone()).await;
        Ok(thread)
    }

    async fn keep(&self, thread: Thread) {
        let mut threads = self.threads.lock().await;
        threads.retain(|(known, _)| known != thread.id());
        threads.push((thread.id().to_owned(), thread));
        let excess = threads.len().saturating_sub(FOLLOWED);
        threads.drain(..excess);
    }

    async fn git(&self, checkout: &Checkout) -> Result<crate::Git, String> {
        Ok(match checkout {
            Checkout::Project(root) => self.host().git(root),
            Checkout::Thread { root, id } => self.thread(root, id).await?.git(),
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
            Call::Git { checkout, call } => git_call(&self.git(&checkout).await?, call).await,
            Call::Config(call) => self.config_call(call).await,
            Call::Agents(call) => agents::call(&self.shared, call).await,
            Call::Remote(call) => listener::call(&self.shared, call).await,
            Call::Invite { kind, access } => to(hosts::invite(
                &self.shared.store.db(),
                kind,
                access,
                now_ms(),
            )?),
            Call::Hosts(call) => self.hosts_call(call).await,
        }
    }

    async fn hosts_call(&self, call: HostsCall) -> Result<Value, String> {
        let shared = &self.shared;
        match call {
            HostsCall::T3Pairing { label } => {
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
                if self.caller.access() == Access::ReadOnly {
                    return Err(REFUSED_CALL.to_owned());
                }
                let root = self
                    .host()
                    .threads()
                    .await?
                    .into_iter()
                    .find(|listed| listed.thread.id == thread)
                    .map(|listed| listed.root)
                    .ok_or("The thread moved here is not listed.")?;
                let handle = self.thread(&root, &thread).await?;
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
                agents::adopt(shared, &root, &handle, carry, self.caller.access()).await?;
                to(())
            }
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
        match call {
            HostCall::Status => to(api::Status {
                t3_version: crate::t3_version().to_owned(),
                pid: std::process::id(),
                revision: self.shared.store.current()?.revision,
                reconciled: self.shared.store.reconciled(),
            }),
            HostCall::Providers => to(host.providers().await?),
            HostCall::EnvironmentName => to(host.environment_name().await?),
            HostCall::EnvironmentMachine => to(host.environment_machine().await?),
            HostCall::Editors => to(host.editors().await?),
            HostCall::EnvironmentId => to(host.environment_id().await?),
            HostCall::Projects => to(host.projects().await?),
            HostCall::GitProjects => to(host.git_projects().await?),
            HostCall::GitHubStatus => to(host.github_status().await?),
            HostCall::LookupRepository { repository } => {
                to(host.lookup_repository(&repository).await?)
            }
            HostCall::Threads => to(host.threads().await?),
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
            HostCall::TextGenerationModel => to(host.text_generation_model().await?),
            HostCall::SetTextGenerationModel(choice) => {
                to(host.set_text_generation_model(&choice).await?)
            }
            HostCall::SourceControlWriterModel => to(host.source_control_writer_model().await?),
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
            HostCall::ProviderStatuses => to(host.provider_statuses().await?),
            HostCall::Usage { days, time_zone } => to(host.usage(days, &time_zone).await?),
            HostCall::UsageLimits { fresh } => to(host.usage_limits(fresh).await?),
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
            HostCall::Catalog { cwd, instance } => to(host.catalog(&cwd, &instance).await?),
        }
    }

    async fn project_call(&self, root: &str, call: ProjectCall) -> Result<Value, String> {
        let project = self.project(root).await?;
        match call {
            ProjectCall::Threads => to(project.threads().await?),
            ProjectCall::Start(start) => {
                let thread = project.start(start).await?;
                let id = thread.id().to_owned();
                self.keep(thread).await;
                to(id)
            }
            ProjectCall::Open(id) => to(self.thread(root, &id).await.map(|_| ())?),
            ProjectCall::OnlyThreadInWorktree(thread) => {
                to(project.only_thread_in_worktree(&thread).await?)
            }
            ProjectCall::Delete { thread, worktree } => {
                self.threads
                    .lock()
                    .await
                    .retain(|(known, _)| *known != thread.id);
                to(project.delete(&thread, worktree).await?)
            }
            ProjectCall::Archive { thread, archived } => {
                to(project.archive(&thread, archived).await?)
            }
            ProjectCall::Rename { thread, title } => to(project.rename(&thread, &title).await?),
            ProjectCall::Change { thread, change } => to(project.change(&thread, &change).await?),
            ProjectCall::Search { query } => to(project.search(&query).await?),
            ProjectCall::MoveThread { thread, root } => {
                to(project.move_thread(&thread, root.as_deref()).await?)
            }
        }
    }

    async fn config_call(&self, call: ConfigCall) -> Result<Value, String> {
        let (store, client) = (&self.shared.store, self.client.as_str());
        match call {
            ConfigCall::Current => to(store.current()?),
            ConfigCall::Propose { summary, changes } => {
                to(store.propose(client, &summary, Proposed::Changes(changes))?)
            }
            ConfigCall::Revert(revision) => to(store.propose(
                client,
                &format!("Back to revision {revision}"),
                Proposed::Restore(revision),
            )?),
            ConfigCall::Pending => to(store.pending()?),
            ConfigCall::Approve(number) => {
                let shared = &self.shared;
                to(store.approve(client, number, |blocks, values| {
                    shared.homes.write(blocks, values, &shared.person_codex)
                })?)
            }
            ConfigCall::Reject(number) => to(store.reject(client, number)?),
            ConfigCall::Log => to(store.log()?),
            ConfigCall::SetValue {
                server,
                kind,
                key,
                value,
            } => {
                let shared = &self.shared;
                to(
                    store.set_value(&server, kind, &key, value.text(), |blocks, values| {
                        shared.homes.write(blocks, values, &shared.person_codex)
                    })?,
                )
            }
            ConfigCall::Follows => to(store.follows()?),
            ConfigCall::Follow(follows) => to(store.follow(&follows)?),
            ConfigCall::Apply {
                workspace,
                blocks,
                overwrite,
            } => {
                let shared = &self.shared;
                to(
                    store.apply(&workspace, &blocks, &overwrite, |blocks, values| {
                        shared.homes.write(blocks, values, &shared.person_codex)
                    })?,
                )
            }
            ConfigCall::Compare { workspace, blocks } => to(store.compare(&workspace, &blocks)?),
            ConfigCall::Check {
                file,
                text,
                mcp_server,
            } => to(crate::config::Checker::from_env()
                .check(&file, &text, mcp_server)
                .await),
        }
    }

    async fn thread_request(
        &self,
        root: &str,
        id: &str,
        call: ThreadCall,
    ) -> Result<Value, String> {
        let thread = self.thread(root, id).await?;
        match call {
            ThreadCall::HandoffStart {
                environment_id,
                project_id,
            } => {
                let state = thread
                    .handoff_start(&environment_id, project_id.as_deref())
                    .await?;
                carry::once_departed(
                    self.shared.clone(),
                    thread,
                    state.clone(),
                    false,
                    carry::Tries::UntilArrived,
                );
                to(state)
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
            call => thread_call(&thread, call).await,
        }
    }

    async fn stream(
        &self,
        id: u64,
        stream: Stream,
        out: &mpsc::Sender<Message>,
        credit: Arc<Semaphore>,
    ) -> Result<(), String> {
        if !self.caller.streams() {
            return Err(REFUSED_CALL.to_owned());
        }
        match stream {
            Stream::Subscribe { root, id: thread } => {
                let followed = self.thread(&root, &thread).await?;
                let (snapshot, events) = followed.subscribe();
                let items = thread_items(events, self.shared.announced.subscribe());
                answer(out, id, to(snapshot)?, items).await;
            }
            Stream::AgentAnnouncements => {
                let items = agent_announcement_items(self.shared.announced.subscribe());
                answer(out, id, Value::Null, items).await;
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
                let changes = self.thread(&root, &thread).await?.lineage_changes().await?;
                let items = unfold(changes, |changes| async move {
                    changes
                        .changed()
                        .await
                        .then_some((Ok(Value::Null), changes))
                });
                answer(out, id, Value::Null, items).await;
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
                let (items, received) = mpsc::channel(preview::QUEUED);
                let _relay = preview::Relay::start(socket, admitted, items);
                answer(out, id, Value::Null, credited(received, credit)).await;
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
                let (items, received) = mpsc::channel(browser::QUEUED);
                let _relay = browser::Relay::start(socket, admitted, items);
                answer(out, id, Value::Null, credited(received, credit)).await;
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
        }
        Ok(())
    }
}

async fn thread_call(thread: &Thread, call: ThreadCall) -> Result<Value, String> {
    use crate::RequestId;
    match call {
        ThreadCall::Title => to(thread.title()),
        ThreadCall::Worktree => to(thread.worktree()),
        ThreadCall::Ended => to(thread.ended()),
        ThreadCall::Snapshot => to(thread.snapshot()),
        ThreadCall::Turns => to(thread.turns()),
        ThreadCall::Statistics => to(thread.statistics()),
        ThreadCall::Context => to(thread.context()),
        ThreadCall::Model => to(thread.model()),
        ThreadCall::Permissions => to(thread.permissions()),
        ThreadCall::Record => to(thread.record()),
        ThreadCall::Send {
            text,
            steer,
            outgoing,
        } => to(thread.send_with(&text, steer, outgoing).await?),
        ThreadCall::Stop => to(thread.stop().await?),
        ThreadCall::Diff {
            from,
            to: until,
            ignore_whitespace,
        } => to(thread.diff(from, until, ignore_whitespace).await?),
        ThreadCall::Revert {
            turn,
            restore_files,
        } => to(thread.revert(turn, restore_files).await?),
        ThreadCall::Fork { turn, thread: id } => to(thread.fork(turn, id).await?),
        ThreadCall::SetPermissions(permissions) => to(thread.set_permissions(permissions).await?),
        ThreadCall::SetModel(model) => to(thread.set_model(&model).await?),
        ThreadCall::SendQueuedNow(turn) => to(thread.send_queued_now(turn).await?),
        ThreadCall::EditQueued { turn, text } => to(thread.edit_queued(turn, &text).await?),
        ThreadCall::CancelQueued(turn) => to(thread.cancel_queued(turn).await?),
        ThreadCall::Respond { request, decision } => {
            to(thread.respond(&RequestId(request), &decision).await?)
        }
        ThreadCall::Answer { request, answers } => {
            to(thread.answer(&RequestId(request), &answers).await?)
        }
        ThreadCall::Dismiss(request) => to(thread.dismiss(&RequestId(request)).await?),
        ThreadCall::AnswerSecret { request, values } => {
            to(thread.answer_secret(&RequestId(request), values).await?)
        }
        ThreadCall::DeclineSecret(request) => {
            to(thread.decline_secret(&RequestId(request)).await?)
        }
        ThreadCall::SetBranch { branch, worktree } => to(thread
            .set_branch(&branch, worktree.as_deref().map(Path::new))
            .await?),
        ThreadCall::StopServer { pid, port } => to(thread.stop_server(pid, port).await?),
        ThreadCall::TerminalOpen {
            terminal,
            cols,
            rows,
        } => to(thread.terminal_open(&terminal, cols, rows).await?),
        ThreadCall::TerminalWrite { terminal, data } => {
            to(thread.terminal_write(&terminal, &data).await?)
        }
        ThreadCall::TerminalResize {
            terminal,
            cols,
            rows,
        } => to(thread.terminal_resize(&terminal, cols, rows).await?),
        ThreadCall::TerminalClear(terminal) => to(thread.terminal_clear(&terminal).await?),
        ThreadCall::TerminalClose(terminal) => to(thread.terminal_close(&terminal).await?),
        ThreadCall::BrowserOpen { url, viewport } => to(thread
            .browser_open(url.as_deref(), viewport.as_ref())
            .await?),
        ThreadCall::BrowserClose(tab) => to(thread.browser_close(&tab).await?),
        ThreadCall::BrowserAdjust { tab, adjust } => {
            to(thread.browser_adjust(&tab, &adjust).await?)
        }
        ThreadCall::BrowserResize { tab, viewport } => {
            to(thread.browser_resize(&tab, &viewport).await?)
        }
        ThreadCall::PreviewOpen(_)
        | ThreadCall::PreviewWrite { .. }
        | ThreadCall::PreviewClose
        | ThreadCall::BrowserInput { .. } => Err("The service relays previews itself.".to_owned()),
        ThreadCall::ListFiles(directory) => to(thread.files().list(directory.as_deref()).await?),
        ThreadCall::ReadFile(path) => to(thread.files().read(&path).await?),
        ThreadCall::WriteFile { path, contents } => {
            to(thread.files().write(&path, &contents).await?)
        }
        ThreadCall::FileShell => to(thread.file_shell().await?),
        ThreadCall::HtmlRenderPage { attachment, title } => {
            to(thread.html_render_page(&attachment, &title).await?)
        }
        ThreadCall::OpenPath {
            path,
            editor,
            reveal,
        } => to(thread.open_path(&path, &editor, reveal).await?),
        ThreadCall::ReadAsset(path) => to(thread.files().asset(&path).await?),
        ThreadCall::SearchFiles(query) => to(thread.files().search(&query).await?),
        ThreadCall::SetAutomationEnabled { id, enabled } => {
            to(thread.set_automation_enabled(&id, enabled).await?)
        }
        ThreadCall::RunAutomationNow(id) => to(thread.run_automation_now(&id).await?),
        ThreadCall::Visit => to(thread.visit().await?),
        ThreadCall::UsageLimits => to(thread.usage_limits().await?),
        ThreadCall::Editors => to(thread.editors().await?),
        ThreadCall::OpenInEditor(editor) => to(thread.open_in_editor(&editor).await?),
        ThreadCall::HostResources => to(thread.host_resources().await?),
        ThreadCall::Repositories => to(thread.repositories().await?),
        ThreadCall::ProjectScripts => to(thread.project_scripts().await?),
        ThreadCall::Lineage => to(thread.lineage().await?),
        ThreadCall::MergeBack => to(thread.merge_back().await?),
        ThreadCall::Disconnect => to(thread.disconnect().await?),
        ThreadCall::StopSubagent(id) => to(thread.stop_subagent(&id).await?),
        ThreadCall::HandoffOptions => to(thread.handoff_options().await?),
        ThreadCall::HandoffStart { .. } => Err("The service starts a handoff itself.".to_owned()),
        ThreadCall::HandoffCancel => to(thread.handoff_cancel().await?),
        ThreadCall::HandoffAdopt => to(thread.handoff_adopt().await?),
    }
}

async fn git_call(git: &crate::Git, call: GitCall) -> Result<Value, String> {
    match call {
        GitCall::Status => to(git.status().await?),
        GitCall::Refs {
            query,
            cursor,
            limit,
        } => to(git.refs(&query, cursor, limit).await?),
        GitCall::RemoteBranches {
            query,
            cursor,
            limit,
        } => to(git.remote_branches(&query, cursor, limit).await?),
        GitCall::BranchPullRequests => to(git.branch_pull_requests().await?),
        GitCall::SearchEntries { query, limit } => to(git.search_entries(&query, limit).await?),
        GitCall::Switch(name) => to(git.switch(&name).await?),
        GitCall::CreateBranch(name) => to(git.create_branch(&name).await?),
        GitCall::Init => to(git.init().await?),
        GitCall::Pull => to(git.pull().await?),
        GitCall::BranchDiff(ignore, base) => to(git.branch_diff(ignore, base.as_deref()).await?),
        GitCall::UncommittedDiff(ignore) => to(git.uncommitted_diff(ignore).await?),
        GitCall::ResolvePullRequest(reference) => to(git.resolve_pull_request(&reference).await?),
        GitCall::CheckOutPullRequest {
            reference,
            worktree,
        } => to(git.check_out_pull_request(&reference, worktree).await?),
        GitCall::Publish {
            provider,
            repository,
            public,
        } => to(git.publish(&provider, &repository, public).await?),
        GitCall::PullRequests(query) => to(git.pull_requests(&query).await?),
        GitCall::PullRequest(number) => to(git.pull_request(number).await?),
        GitCall::RunPullRequestAction {
            number,
            action,
            merge_method,
            update_method,
            expected_head_sha,
        } => to(git
            .run_pull_request_action(
                number,
                &action,
                merge_method.as_deref(),
                update_method.as_deref(),
                expected_head_sha.as_deref(),
            )
            .await?),
        GitCall::PullRequestFiles { number, commit } => {
            to(git.pull_request_files(number, commit.as_deref()).await?)
        }
        GitCall::PullRequestTimeline(number) => to(git.pull_request_timeline(number).await?),
        GitCall::SubmitReview {
            number,
            verdict,
            body,
            comments,
        } => to(git
            .submit_review(number, verdict, &body, comments.as_slice())
            .await?),
        GitCall::PullRequestThreads(number) => to(git.pull_request_threads(number).await?),
        GitCall::PullRequestThreadComments {
            number,
            thread,
            cursor,
        } => to(git
            .pull_request_thread_comments(number, &thread, &cursor)
            .await?),
        GitCall::ReplyToThread {
            number,
            thread,
            body,
        } => to(git.reply_to_thread(number, &thread, &body).await?),
        GitCall::ResolveThread {
            number,
            thread,
            resolved,
        } => to(git.resolve_thread(number, &thread, resolved).await?),
        GitCall::UpdateComment {
            number,
            comment,
            body,
        } => to(git.update_comment(number, &comment, &body).await?),
        GitCall::ReviewGuide(number) => to(git.review_guide(number).await?),
        GitCall::GenerateReviewGuide(number) => to(git.generate_review_guide(number).await?),
        GitCall::PullRequestViewed(number) => to(git.pull_request_viewed(number).await?),
        GitCall::SetPullRequestViewed { number, files } => {
            to(git.set_pull_request_viewed(number, files).await?)
        }
        GitCall::CommentOnPullRequest { number, body } => {
            to(git.comment_on_pull_request(number, &body).await?)
        }
        GitCall::PullRequestWorktree(reference) => {
            to(git.pull_request_worktree(&reference).await?)
        }
        GitCall::Issues(query) => to(git.issues(&query).await?),
        GitCall::Issue(reference) => to(git.issue(&reference).await?),
        GitCall::IssueComments { reference, cursor } => {
            to(git.issue_comments(&reference, &cursor).await?)
        }
        GitCall::CommentOnIssue {
            reference,
            body,
            audience,
        } => to(git
            .comment_on_issue(&reference, &body, audience.as_deref())
            .await?),
        GitCall::ReactToIssue {
            reference,
            subject,
            content,
            reacted,
        } => to(git
            .react_to_issue(&reference, subject.as_deref(), &content, reacted)
            .await?),
        GitCall::IssueThreads(reference) => to(git.issue_threads(&reference).await?),
        GitCall::UpdateIssue { reference, edit } => to(git.update_issue(&reference, &edit).await?),
        GitCall::SetIssueState { reference, state } => {
            to(git.set_issue_state(&reference, &state).await?)
        }
        GitCall::IssueCandidates { scope, query } => {
            to(git.issue_candidates(&scope, query.as_deref()).await?)
        }
    }
}

fn credited<T>(
    received: mpsc::Receiver<T>,
    credit: Arc<Semaphore>,
) -> impl futures_util::Stream<Item = T> {
    unfold((received, credit), |(mut received, credit)| async move {
        credit.acquire().await.ok()?.forget();
        Some((received.recv().await?, (received, credit)))
    })
}
