use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::thread::JoinHandle;
use std::time::Duration;

use liquid_channel::{
    CLIENT_WAIT, Failure, MAX_CLIENTS, MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES, Request, Response,
    off_path,
};
use liquid_core::{Actor, Changed, PageSearch};
use rustix::event::{PollFd, PollFlags, poll};
use serde_json::Value;

use crate::api::replica::LiquidWorkspace;
use crate::state::{Inner, state_of};
use crate::threads;

const FAILED_WAIT: Duration = Duration::from_millis(20);
const BETWEEN_ROUNDS: Duration = Duration::from_millis(1);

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
    pub(crate) fn start(path: &Path, state: Weak<Mutex<Inner>>) -> Result<Self, String> {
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
        let folder = folder.to_path_buf();
        let accept = std::thread::spawn(move || accept_loop(listener, state, stopped, folder));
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

fn accept_loop(
    listener: UnixListener,
    state: Weak<Mutex<Inner>>,
    stopped: UnixStream,
    folder: PathBuf,
) {
    let clients = Arc::new(AtomicUsize::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let mut serving: Vec<(Weak<UnixStream>, JoinHandle<()>)> = Vec::new();
    while runs_on(&stopped, || until_ready(&listener, &stopped)) {
        match listener.accept() {
            Ok((stream, _)) => {
                let _ = stream.set_nonblocking(false);
                if clients.fetch_add(1, Ordering::SeqCst) >= MAX_CLIENTS {
                    clients.fetch_sub(1, Ordering::SeqCst);
                    let busy = Failure::limit(
                        "busy",
                        format!("The channel serves at most {MAX_CLIENTS} clients at once."),
                        MAX_CLIENTS,
                        None,
                    );
                    let _ = answer(&stream, &Err(busy));
                    continue;
                }
                let stream = Arc::new(stream);
                let handle = Arc::downgrade(&stream);
                let state = state.clone();
                let clients = Arc::clone(&clients);
                let folder = folder.clone();
                let stop = Arc::clone(&stop);
                let thread = std::thread::spawn(move || {
                    serve(&stream, &state, &folder, &stop);
                    drop(stream);
                    clients.fetch_sub(1, Ordering::SeqCst);
                });
                serving.retain(|(_, thread)| !thread.is_finished());
                serving.push((handle, thread));
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => {}
            Err(_) => std::thread::sleep(FAILED_WAIT),
        }
    }
    stop.store(true, Ordering::SeqCst);
    for (handle, thread) in serving {
        if let Some(stream) = handle.upgrade() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        let _ = thread.join();
    }
}

fn serve(stream: &UnixStream, state: &Weak<Mutex<Inner>>, folder: &Path, stop: &AtomicBool) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(CLIENT_WAIT));
    let outcome = if owner_only(stream) {
        call(stream, state, folder, stop)
    } else {
        Err(Failure::new(
            "forbidden",
            "Only the account that runs Liquid may use the channel.",
        ))
    };
    let _ = answer(stream, &outcome);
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

fn call(
    stream: &UnixStream,
    state: &Weak<Mutex<Inner>>,
    folder: &Path,
    stop: &AtomicBool,
) -> Result<Value, Failure> {
    let mut reader = BufReader::new(stream);
    let line = read_line(&mut reader)?;
    let request: Request = serde_json::from_slice(&line).map_err(|error| {
        Failure::new(
            "bad_request",
            format!("The request is no JSON object: {error}."),
        )
    })?;
    let shared = state
        .upgrade()
        .ok_or_else(|| Failure::new("closed", "The Workspace is closed."))?;
    let workspace = LiquidWorkspace::shared(shared);
    let host = threads::host().ok_or_else(|| {
        Failure::new(
            "busy",
            "Liquid is still connecting to this computer's agent host. Try again.",
        )
    })?;
    let profile = threads::profile_of(folder, &request.thread);
    let mut inner = state_of(&workspace.inner).map_err(|error| Failure::new("stopped", error))?;
    if let Some(listed) = threads::listing() {
        let ended = inner
            .workspace
            .end_ended_agent_grants(listed.at, &listed.host, &listed.live);
        if !matches!(&ended, Ok(done) if done.is_empty()) {
            inner.notify(&[Changed::Workspace]);
        }
        ended?;
    }
    let mut announced = Vec::new();
    let actor =
        inner
            .workspace
            .agent_actor(&host, &request.thread, profile.as_ref(), &mut announced);
    inner.notify(&announced);
    let actor: Actor = actor?;
    drop(inner);
    if request.command == "page import" {
        let mut out = stream;
        return workspace.import_for(actor, &request.args, &mut reader, &mut out);
    }
    if request.command == "app render" {
        return workspace.render_for(&actor, &request.args, &mut reader, stop);
    }
    if request.command == "app draft write" && !request.args["size"].is_null() {
        return workspace.write_asset_for(&actor, &request.args, &mut reader, stop);
    }
    if request.command == "chart read" {
        let read = workspace.drawn(|inner| {
            let asked = inner.workspace.asked_chart(&actor, &request.args);
            asked.map(Some)
        });
        return Ok(read?.map_or(Value::Null, |(named, chart)| named.answer(&chart)));
    }
    let mut inner = state_of(&workspace.inner).map_err(|error| Failure::new("stopped", error))?;
    let check = inner
        .workspace
        .start_check(&actor, &request.command, &request.args)?;
    if let Some(check) = check {
        inner.release_unfollowed();
        drop(inner);
        let done = check.run();
        let mut inner =
            state_of(&workspace.inner).map_err(|error| Failure::new("stopped", error))?;
        return inner.workspace.end_check(done);
    }
    if request.command == "pages"
        && let Some(search) = inner.workspace.page_search(&actor, &request.args)?
    {
        drop(inner);
        return pages_found(&workspace, search);
    }
    let (value, changed) = inner.workspace.cli(actor, &request.command, request.args)?;
    inner.notify(&changed);
    inner.release_unfollowed();
    Ok(value)
}

fn pages_found(workspace: &LiquidWorkspace, mut search: PageSearch) -> Result<Value, Failure> {
    loop {
        let mut inner =
            state_of(&workspace.inner).map_err(|error| Failure::new("stopped", error))?;
        let round = inner.workspace.search_on(&mut search);
        inner.release_unfollowed();
        drop(inner);
        if let Some(found) = round? {
            return Ok(found);
        }
        std::thread::sleep(BETWEEN_ROUNDS);
    }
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

pub(crate) fn answer(stream: &UnixStream, outcome: &Result<Value, Failure>) -> std::io::Result<()> {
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
    (&*stream).write_all(&bytes)
}

impl LiquidWorkspace {
    pub(crate) fn serve(&mut self, path: &Path) -> Result<(), String> {
        self.registry = Some(threads::folder_of(path));
        self.channel = Some(Channel::start(path, Arc::downgrade(&self.inner))?);
        Ok(())
    }
}
