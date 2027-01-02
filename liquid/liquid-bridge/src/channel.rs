use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, Weak};
use std::thread::{Builder, JoinHandle};
use std::time::{Duration, Instant};

use liquid_app_runtime::until;
use liquid_channel::{
    CLIENT_WAIT, Failure, MAX_CLIENTS, MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES, Request, Response,
    Waits, off_path,
};
use liquid_core::{Actor, CheckRun, Lister, PageSearch};
use rustix::event::{PollFd, PollFlags, poll};
use serde_json::Value;

use crate::api::replica::LiquidWorkspace;
use crate::app_action::{act, load_ahead};
use crate::charts::Settled;
use crate::life::Life;
use crate::linked::Link;
use crate::state::{Door, Inner, State, locked};
use crate::threads;
use crate::waiting::{Awaited, Waiting};

const FAILED_WAIT: Duration = Duration::from_millis(20);
const EACH_WAITING: Duration = Duration::from_millis(100);
const BETWEEN_ROUNDS: Duration = Duration::from_millis(1);
pub(crate) const SIGN_OF_LIFE: Duration = Duration::from_secs(3);

pub(crate) fn link_liq(link: &Path, bundled: &Path) -> Option<String> {
    liquid_channel::point_liq_link(link, bundled)
        .err()
        .map(|reason| format!("Liquid could not link liq: {reason}"))
}

pub(crate) struct Channel {
    path: PathBuf,
    stop: Option<UnixStream>,
    accept: Option<JoinHandle<()>>,
}

impl Channel {
    pub(crate) fn start(path: &Path, registry: PathBuf, door: Door) -> Result<Self, String> {
        let folder = path
            .parent()
            .ok_or_else(|| "the channel path has no folder".to_string())?;
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))
            .map_err(|error| error.to_string())?;
        let _ = std::fs::remove_file(off_path(path));
        if path.exists() {
            if UnixStream::connect(path).is_ok() {
                return Err("another Liquid session serves the channel".into());
            }
            std::fs::remove_file(path).map_err(|error| error.to_string())?;
        }
        let (stop, stopped) = stop_signal().map_err(|error| error.to_string())?;
        let listener = UnixListener::bind(path).map_err(|error| error.to_string())?;
        let private = std::fs::Permissions::from_mode(0o600);
        let prepared = listener
            .set_nonblocking(true)
            .and_then(|()| std::fs::set_permissions(path, private));
        if let Err(error) = prepared {
            let _ = std::fs::remove_file(path);
            return Err(error.to_string());
        }
        let accept = std::thread::spawn(move || accept_loop(listener, door, stopped, registry));
        Ok(Self {
            path: path.to_path_buf(),
            stop: Some(stop),
            accept: Some(accept),
        })
    }
}

impl Drop for Channel {
    fn drop(&mut self) {
        self.stop = None;
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
        let _ = std::fs::remove_file(&self.path);
    }
}

pub(crate) fn stop_signal() -> std::io::Result<(UnixStream, UnixStream)> {
    let (stop, stopped) = UnixStream::pair()?;
    stopped.set_nonblocking(true)?;
    Ok((stop, stopped))
}

fn until_ready(listener: &UnixListener, stopped: &UnixStream) -> rustix::io::Result<()> {
    let mut ready = [
        PollFd::new(listener, PollFlags::IN),
        PollFd::new(stopped, PollFlags::IN),
    ];
    poll(&mut ready, None).map(|_| ())
}

pub(crate) fn runs_on(mut stopped: &UnixStream, wait: impl Fn() -> rustix::io::Result<()>) -> bool {
    if !matches!(wait(), Ok(()) | Err(rustix::io::Errno::INTR)) {
        std::thread::sleep(FAILED_WAIT);
    }
    !matches!(stopped.read(&mut [0]), Ok(0))
}

fn no_room() -> Failure {
    Failure::new(
        "busy",
        "This computer has no room for another call right now. Try again.",
    )
}

pub(crate) struct Client(Arc<AtomicUsize>);

impl Client {
    pub(crate) fn of(clients: &Arc<AtomicUsize>) -> Option<Self> {
        let client = Self(Arc::clone(clients));
        (clients.fetch_add(1, Ordering::SeqCst) < MAX_CLIENTS).then_some(client)
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

fn accept_loop(listener: UnixListener, door: Door, stopped: UnixStream, folder: PathBuf) {
    let clients = Arc::new(AtomicUsize::new(0));
    let life = Life::new();
    let waiting = Arc::new(Waiting::new(EACH_WAITING));
    let mut serving: Vec<(Weak<UnixStream>, JoinHandle<()>)> = Vec::new();
    while runs_on(&stopped, || until_ready(&listener, &stopped)) {
        match listener.accept() {
            Ok((stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let Some(client) = Client::of(&clients) else {
                    let busy = Failure::limit(
                        "busy",
                        format!("The channel serves at most {MAX_CLIENTS} clients at once."),
                        MAX_CLIENTS,
                        None,
                    );
                    let _ = answer(&mut &stream, &Err(busy));
                    continue;
                };
                let stream = Arc::new(stream);
                let served = Arc::clone(&stream);
                let door = door.clone();
                let folder = folder.clone();
                let life = life.clone();
                let waiting = Arc::clone(&waiting);
                let thread = Builder::new().spawn(move || {
                    let _client = client;
                    let caller = Caller::Here {
                        folder: &folder,
                        life: &life,
                        waiting: &waiting,
                    };
                    serve(&served, &door, &caller);
                    drop(served);
                });
                serving.retain(|(_, thread)| !thread.is_finished());
                match thread {
                    Ok(thread) => serving.push((Arc::downgrade(&stream), thread)),
                    Err(_) => drop(answer(&mut &*stream, &Err(no_room()))),
                }
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => {}
            Err(_) => std::thread::sleep(FAILED_WAIT),
        }
    }
    life.end();
    for (handle, thread) in serving {
        if let Some(stream) = handle.upgrade() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        let _ = thread.join();
    }
}

fn serve(stream: &UnixStream, door: &Door, caller: &Caller<'_>) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(CLIENT_WAIT));
    let _ = stream.set_write_timeout(Some(CLIENT_WAIT));
    if !owner_only(stream) {
        let forbidden = Failure::new(
            "forbidden",
            "Only the account that runs Liquid may use the channel.",
        );
        let _ = answer(&mut &*stream, &Err(forbidden));
        return;
    }
    let out = Mutex::new(stream);
    answered(&out, SIGN_OF_LIFE, || {
        call(&mut BufReader::new(stream), &out, door, caller)
    });
}

pub(crate) fn answered<W: Write + Send>(
    out: &Mutex<W>,
    alive: Duration,
    work: impl FnOnce() -> Result<Value, Failure>,
) {
    answered_with(Builder::new(), out, alive, work);
}

pub(crate) fn answered_with<W: Write + Send>(
    beside: Builder,
    out: &Mutex<W>,
    alive: Duration,
    work: impl FnOnce() -> Result<Value, Failure>,
) {
    let outcome = std::thread::scope(|scope| {
        let (working, done) = channel::<()>();
        let goes_on = beside.spawn_scoped(scope, move || {
            while done.recv_timeout(alive) == Err(RecvTimeoutError::Timeout) {
                let mut out = locked(out);
                let _ = out.write_all(b" ").and_then(|()| out.flush());
            }
        });
        goes_on.map_err(|_| no_room())?;
        let outcome = work();
        drop(working);
        outcome
    });
    let _ = answer(&mut *locked(out), &outcome);
}

struct Lines<'a, W>(&'a Mutex<W>, Vec<u8>);

impl<W: Write> Write for Lines<'_, W> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.1.write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let mut out = locked(self.0);
        out.write_all(&std::mem::take(&mut self.1))?;
        out.flush()
    }
}

fn owner_only(stream: &UnixStream) -> bool {
    peer_uid(stream).is_some_and(|uid| uid == rustix::process::getuid().as_raw())
}

#[cfg(target_os = "linux")]
fn peer_uid(stream: &UnixStream) -> Option<u32> {
    use std::os::fd::AsRawFd;
    let mut credentials = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut length = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut credentials as *mut libc::ucred).cast(),
            &mut length,
        )
    };
    (result == 0).then_some(credentials.uid)
}

#[cfg(not(target_os = "linux"))]
fn peer_uid(stream: &UnixStream) -> Option<u32> {
    use std::os::fd::AsRawFd;
    let mut uid: libc::uid_t = 0;
    let mut gid: libc::gid_t = 0;
    let result = unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) };
    (result == 0).then_some(uid)
}

pub(crate) enum Caller<'a> {
    Here {
        folder: &'a Path,
        life: &'a Life,
        waiting: &'a Waiting,
    },
    Linked {
        link: &'a Link,
        thread: &'a str,
        life: &'a Life,
        turn: &'a (dyn Fn(&str) -> Option<String> + Sync),
    },
}

const LONGEST_RUN: usize = 200;
const READS: [&str; 20] = [
    "app read",
    "app render",
    "apps",
    "automation list",
    "chart read",
    "code read",
    "comment list",
    "history",
    "page read",
    "pages",
    "proposals",
    "routines",
    "sources",
    "status",
    "table export",
    "table read",
    "table rows",
    "tables",
    "templates",
    "view rows",
];

pub(crate) fn stopped() -> Failure {
    Failure::new("stopped", "Liquid ended this call. Run the command again.")
}

impl Caller<'_> {
    pub(crate) fn linked(&self) -> bool {
        matches!(self, Self::Linked { .. })
    }

    pub(crate) fn life(&self) -> &Life {
        match self {
            Self::Here { life, .. } | Self::Linked { life, .. } => life,
        }
    }

    fn running_turn(&self, request: &Request) -> Option<String> {
        if READS.contains(&request.command.as_str()) {
            return None;
        }
        let turn = match self {
            Self::Here { .. } => threads::running_turn(&request.thread),
            Self::Linked { thread, turn, .. } => turn(thread),
        };
        turn.filter(|run| run.len() <= LONGEST_RUN)
    }

    fn waiting(&self) -> &Waiting {
        match self {
            Self::Here { waiting, .. } => waiting,
            Self::Linked { link, .. } => &link.limits.waiting,
        }
    }

    fn awaits(&self, request: &Request) -> Option<Awaited> {
        request.waits?;
        let thread = match self {
            Self::Here { .. } => request.thread.clone(),
            Self::Linked { thread, .. } => (*thread).to_owned(),
        };
        let proposal = request.args["wait"]
            .as_str()
            .filter(|_| request.command == "proposals");
        Some(match proposal {
            Some(id) => Awaited::Proposal {
                thread,
                id: id.to_owned(),
            },
            None => Awaited::Grant { thread },
        })
    }

    fn listed(&self, actor: &Actor) -> Result<(), Failure> {
        let Actor::Agent { host, thread, .. } = actor else {
            return Ok(());
        };
        let listing = match self {
            Self::Here { .. } => threads::listing().filter(|listing| listing.host == *host),
            Self::Linked { link, .. } => locked(&link.listed).clone(),
        };
        let listing = listing.ok_or_else(|| {
            Failure::new(
                "busy",
                "Liquid is still reading the threads of this agent host. Try again.",
            )
        })?;
        match listing.live.contains(thread) {
            true => Ok(()),
            false => Err(Failure::new(
                "refused",
                "T3 Code does not list this thread on this agent host.",
            )),
        }
    }

    fn told(&self, awaited: Option<Awaited>, value: &mut Value) {
        let Some(awaited @ Awaited::Proposal { .. }) = awaited else {
            return;
        };
        match value["state"] == "waiting" {
            true => value["again"] = self.waiting().again(awaited, Instant::now()).into(),
            false => self.waiting().ended(&awaited),
        }
    }

    pub(crate) fn actor(
        &self,
        inner: &mut Inner,
        thread: &str,
        waits: Option<Waits>,
    ) -> Result<Actor, Failure> {
        let actor = self.known(inner, thread, waits)?;
        match self.life().over() {
            true => Err(stopped()),
            false => Ok(actor),
        }
    }

    fn known(
        &self,
        inner: &mut Inner,
        thread: &str,
        waits: Option<Waits>,
    ) -> Result<Actor, Failure> {
        match self {
            Self::Here {
                folder, waiting, ..
            } => {
                let host = threads::host().ok_or_else(|| {
                    Failure::new(
                        "busy",
                        "Liquid is still connecting to this computer's agent host. Try again.",
                    )
                })?;
                inner.know_this_computer()?;
                if let Some(listing) = threads::listing() {
                    inner.end_unlisted(&listing, Lister::Here(&listing.host))?;
                }
                let profile = threads::profile_of(folder, thread);
                if waits == Some(Waits::Proposal) {
                    let known = &mut inner.workspace;
                    return known.known_agent(&host, thread, profile.as_ref());
                }
                let mut announced = Vec::new();
                let actor =
                    inner
                        .workspace
                        .agent_actor(&host, thread, profile.as_ref(), &mut announced);
                inner.notify(&announced);
                let awaited = Awaited::Grant {
                    thread: thread.to_owned(),
                };
                match actor {
                    Err(mut failure) if waits.is_some() && failure.code == "no_grant" => {
                        failure.again = Some(waiting.again(awaited, Instant::now()));
                        Err(failure)
                    }
                    decided => {
                        waiting.ended(&awaited);
                        decided
                    }
                }
            }
            Self::Linked { link, thread, .. } => {
                inner.know_this_computer()?;
                let listed = locked(&link.listed).clone();
                if let Some(listing) = listed {
                    inner.end_unlisted(&listing, Lister::Over(&link.held.link))?;
                }
                inner.workspace.linked_agent_actor(&link.held.link, thread)
            }
        }
    }

    pub(crate) fn refusal(&self, door: &Door, failure: Failure) -> Failure {
        let known = door.open().and_then(|workspace| {
            let mut inner = workspace.state()?;
            Ok(self.actor(&mut inner, "", None).err())
        });
        match known {
            Ok(Some(known)) if known.code == liquid_core::no_access().code => known,
            _ => failure,
        }
    }
}

pub(crate) fn call<W: Write>(
    reader: &mut dyn BufRead,
    out: &Mutex<W>,
    door: &Door,
    caller: &Caller<'_>,
) -> Result<Value, Failure> {
    let lives = [caller.life(), door.life()].map(Life::clone);
    let over = move || lives.iter().any(Life::over);
    until(over, || done(reader, out, door, caller))
}

fn done<W: Write>(
    reader: &mut dyn BufRead,
    out: &Mutex<W>,
    door: &Door,
    caller: &Caller<'_>,
) -> Result<Value, Failure> {
    let line = read_line(reader)?;
    let request: Request = serde_json::from_slice(&line).map_err(|error| {
        Failure::new(
            "bad_request",
            format!("The request is no JSON object: {error}."),
        )
    })?;
    let turn = caller.running_turn(&request);
    let who = |inner: &mut Inner| {
        let actor = caller.actor(inner, &request.thread, request.waits)?;
        inner.workspace.in_turn(turn.clone());
        Ok(actor)
    };
    let awaited = caller.awaits(&request);
    let (command, args) = (request.command.as_str(), &request.args);
    match command {
        "page import" => {
            let mut out = Lines(out, Vec::new());
            return door.import_for(&who, args, reader, &mut out);
        }
        "table import" => return door.import_tables_for(&who, args, reader),
        "app render" => return door.render_for(&who, args, reader, caller),
        "app draft write" if !args["size"].is_null() => {
            return door.write_asset_for(&who, args, reader, caller.life());
        }
        "chart read" => return door.chart_for(&who, args),
        "app run" => return door.run_for(&who, args),
        _ => {}
    }
    let _opened = match command {
        "app read" if args["save"].is_null() => load_ahead(&opened(door)?.inner, |inner| {
            let actor = who(inner)?;
            inner.workspace.app_to_list(&actor, args)
        }),
        _ => None,
    };
    let begun = door.step(&who, |inner, actor| {
        if command == "routine add" {
            caller.listed(&actor)?;
        }
        if let Some(check) = inner
            .workspace
            .start_check(&actor, command, &request.args)?
        {
            return Ok(Begun::Check(check));
        }
        if command == "pages"
            && let Some(search) = inner.workspace.page_search(&actor, &request.args)?
        {
            return Ok(Begun::Search(Box::new(search)));
        }
        let done = inner.workspace.cli(actor, command, request.args);
        let (mut value, changed) = done?;
        caller.told(awaited, &mut value);
        inner.notify(&changed);
        Ok(Begun::Done(value))
    })?;
    match begun {
        Begun::Done(value) => Ok(value),
        Begun::Check(check) => {
            let done = check.run();
            door.step(&who, |inner, _| inner.workspace.end_check(done))
        }
        Begun::Search(mut search) => loop {
            let found = door.step(&who, |inner, _| inner.workspace.search_on(&mut search))?;
            if let Some(found) = found {
                return Ok(found);
            }
            std::thread::sleep(BETWEEN_ROUNDS);
        },
    }
}

enum Begun {
    Done(Value),
    Check(CheckRun),
    Search(Box<PageSearch>),
}

pub(crate) type Who<'a> = dyn Fn(&mut Inner) -> Result<Actor, Failure> + 'a;

impl Door {
    pub(crate) fn step<T>(
        &self,
        who: &Who<'_>,
        work: impl FnOnce(&mut Inner, Actor) -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        let workspace = opened(self)?;
        let mut inner = state(&workspace)?;
        let actor = who(&mut inner)?;
        let done = work(&mut inner, actor);
        inner.workspace.in_turn(None);
        inner.release_unfollowed();
        done
    }

    fn run_for(&self, who: &Who<'_>, args: &Value) -> Result<Value, Failure> {
        let run = act(
            &opened(self)?.inner,
            true,
            |inner| {
                let actor = who(inner)?;
                let leased = inner.workspace.lease_run(&actor, args);
                inner.workspace.in_turn(None);
                leased
            },
            |inner, run| {
                inner.notify(&run.changed());
                Ok(run.answer())
            },
        );
        run.map_err(|mut failure: Failure| {
            if failure.code == "limit" {
                failure.command.get_or_insert_with(|| "app run".into());
            }
            failure
        })
    }

    pub(crate) fn chart_for(&self, who: &Who<'_>, args: &Value) -> Result<Value, Failure> {
        let read = opened(self)?.settled(
            |inner| {
                let actor = who(inner)?;
                inner.workspace.in_turn(None);
                inner.workspace.asked_chart(&actor, args).map(Some)
            },
            liquid_core::OverTime::draw,
            |inner, named, settled| {
                if let Settled::OverTime(plan, _) = &settled {
                    let actor = who(inner)?;
                    inner.workspace.in_turn(None);
                    inner.workspace.recheck_chart(&actor, &named, plan)?;
                }
                Ok((named, settled.chart()))
            },
        )?;
        Ok(read
            .map(|(named, chart)| named.answer(&chart))
            .unwrap_or_default())
    }
}

pub(crate) fn opened(door: &Door) -> Result<LiquidWorkspace, Failure> {
    door.open().map_err(|error| Failure::new("closed", error))
}

pub(crate) fn state(workspace: &LiquidWorkspace) -> Result<State<'_>, Failure> {
    let state = workspace.state();
    state.map_err(|error| Failure::new("stopped", error))
}

pub(crate) fn read_line(reader: &mut dyn BufRead) -> Result<Vec<u8>, Failure> {
    let too_large = || {
        Failure::limit(
            "too_large",
            format!("A request is at most {MAX_REQUEST_BYTES} bytes."),
            MAX_REQUEST_BYTES,
            None,
        )
    };
    let mut line = Vec::new();
    Read::take(&mut *reader, MAX_REQUEST_BYTES as u64 + 1)
        .read_until(b'\n', &mut line)
        .map_err(|error| Failure::new("bad_request", error.to_string()))?;
    if line.last() == Some(&b'\n') {
        line.pop();
    }
    if line.len() > MAX_REQUEST_BYTES {
        return Err(too_large());
    }
    Ok(line)
}

pub(crate) fn answer(out: &mut dyn Write, outcome: &Result<Value, Failure>) -> std::io::Result<()> {
    let response = Response::from(outcome.clone());
    let mut bytes = serde_json::to_vec(&response).unwrap_or_default();
    if bytes.len() + 1 > MAX_RESPONSE_BYTES {
        bytes = serde_json::to_vec(&Response::from(Err(Failure::limit(
            "too_large",
            format!("An answer is at most {MAX_RESPONSE_BYTES} bytes."),
            MAX_RESPONSE_BYTES,
            None,
        ))))
        .unwrap_or_default();
    }
    bytes.push(b'\n');
    out.write_all(&bytes)?;
    out.flush()
}

impl LiquidWorkspace {
    pub(crate) fn serve(&mut self, path: &Path) -> Result<(), String> {
        self.serve_in(path, threads::folder_of(path))
    }

    pub(crate) fn serve_in(&mut self, path: &Path, registry: PathBuf) -> Result<(), String> {
        self.registry = Some(registry.clone());
        self.channel = Some(Channel::start(path, registry, self.door())?);
        Ok(())
    }
}
