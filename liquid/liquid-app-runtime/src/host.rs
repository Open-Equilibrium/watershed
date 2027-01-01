use crate::{
    AppError, AppErrorKind, AppSource, MAX_WORKER_REQUEST_BYTES, MAX_WORKER_RESPONSE_BYTES,
    WALL_CLOCK_LIMIT_MS, cut,
    error::{limit, run, worker},
    own_time::OwnTime,
    protocol::{Request, Response, frame, read_frame},
    sandbox::{self, Confinement},
    usage::{Usage, Watched},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{BufReader, Write},
    mem::take,
    path::{Path, PathBuf},
    process::{Child, Stdio},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

const WORKER: &str = "liquid-app-worker";
const UNEXPECTED: &str = "the App worker sent an unexpected response";

#[derive(Debug, Clone, PartialEq)]
pub struct LoadReport {
    pub declaration: Value,
    pub notes: Vec<String>,
}

pub trait Host {
    fn request(&mut self, request: &Value) -> Result<Value, AppError>;

    fn waits(&mut self) {}
}

#[derive(Debug, Default, Deserialize)]
pub struct Review {
    pub errors: Vec<String>,
    pub notes: Vec<String>,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ViewRequest {
    Watch {
        slot: u64,
        name: String,
        #[serde(default)]
        args: Value,
    },
    Action {
        name: String,
        #[serde(default)]
        args: Value,
        #[serde(default)]
        pressed: bool,
    },
}

impl ViewRequest {
    pub fn parse(request: &Value) -> Result<Self, AppError> {
        Self::deserialize(request).map_err(|_| run("a view reads its data through its queries"))
    }
}

pub struct AppWorker {
    program: PathBuf,
    confinement: Confinement,
    process: Option<Process>,
    app: Option<(String, AppSource)>,
    ready: bool,
    views: BTreeMap<u64, Watched>,
    #[cfg(test)]
    ends_when_seen: bool,
}

#[derive(Default)]
struct Exit {
    closed: bool,
    notify: Option<Box<dyn FnOnce() + Send>>,
}

pub(crate) struct Process {
    exit: Arc<Mutex<Exit>>,
    child: Child,
    requests: Sender<Vec<u8>>,
    responses: Receiver<Result<Vec<u8>, AppError>>,
}

impl Process {
    pub(crate) fn start(
        program: &Path,
        confinement: Confinement,
        flag: Option<&str>,
        max_response: usize,
    ) -> Result<Self, AppError> {
        cut::check()?;
        let program = sandbox::worker_file(program)?;
        let mut child = sandbox::command(&program, confinement)?
            .args(flag)
            .env_clear()
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| worker(format!("the App worker did not start: {error}")))?;
        let mut stdin = child.stdin.take().expect("stdin is piped");
        let mut stdout = BufReader::new(child.stdout.take().expect("stdout is piped"));
        let (requests, frames) = mpsc::channel::<Vec<u8>>();
        thread::spawn(move || {
            frames
                .into_iter()
                .try_for_each(|frame| stdin.write_all(&frame))
        });
        let (responses, received) = mpsc::channel();
        let exit = Arc::new(Mutex::new(Exit::default()));
        let stopped = exit.clone();
        thread::spawn(move || {
            while let Some(frame) = read_frame(&mut stdout, max_response).transpose() {
                let failed = frame.is_err();
                if responses.send(frame).is_err() || failed {
                    break;
                }
            }
            let mut end = stopped.lock().expect("worker exit");
            end.closed = true;
            if let Some(notify) = end.notify.take() {
                drop(end);
                notify();
            }
        });
        Ok(Self {
            exit,
            child,
            requests,
            responses: received,
        })
    }

    pub(crate) fn exchange(
        &self,
        frame: Vec<u8>,
        deadline: Instant,
        waits: &mut dyn FnMut(),
    ) -> Result<Vec<u8>, AppError> {
        self.requests.send(frame).map_err(|_| stopped())?;
        cut::receive(&self.responses, deadline, wall_clock_limit, waits)?
            .unwrap_or_else(|| Err(stopped()))
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl AppWorker {
    pub fn spawn(program: &Path, confinement: Confinement) -> Result<Self, AppError> {
        let mut this = Self {
            program: sandbox::worker_file(program)?,
            confinement,
            process: None,
            app: None,
            ready: false,
            views: BTreeMap::new(),
            #[cfg(test)]
            ends_when_seen: false,
        };
        this.start()?;
        Ok(this)
    }

    pub fn on_exit(&self, notify: impl FnOnce() + Send + 'static) {
        if let Some(process) = &self.process {
            let mut exit = process.exit.lock().expect("worker exit");
            if !exit.closed {
                exit.notify = Some(Box::new(notify));
                return;
            }
        }
        notify();
    }

    pub fn pid(&self) -> Option<u32> {
        self.process.as_ref().map(|process| process.child.id())
    }

    pub fn load(&mut self, entry: &str, app: impl Into<AppSource>) -> Result<LoadReport, AppError> {
        let previous = self.app.replace((entry.to_owned(), app.into()));
        self.ready = false;
        self.views.clear();
        self.reload(&own_time())
            .inspect_err(|_| self.app = previous)
    }

    pub fn loads(&self, entry: &str, app: &AppSource) -> bool {
        matches!(&self.app, Some((loaded, held)) if loaded == entry && held == app)
    }

    pub fn call_with(
        &mut self,
        export: &str,
        args: &[Value],
        host: &mut dyn Host,
    ) -> Result<Value, AppError> {
        let (export, args) = (export.to_owned(), args.to_vec());
        self.request(
            Request::Call { export, args },
            &mut Watched::default(),
            host,
        )
    }

    pub fn open_view(&mut self, view: u64, host: &mut dyn Host) -> Result<Value, AppError> {
        self.reopen_view(view, None, host)
    }

    pub fn reopen_view(
        &mut self,
        view: u64,
        failed: Option<String>,
        host: &mut dyn Host,
    ) -> Result<Value, AppError> {
        let mut watched = Watched::default();
        let tree = self.request(Request::OpenView { view, failed }, &mut watched, host)?;
        self.views.insert(view, watched);
        Ok(tree)
    }

    pub fn view_event(
        &mut self,
        view: u64,
        handler: u64,
        value: Value,
        host: &mut dyn Host,
    ) -> Result<Value, AppError> {
        self.render(view, "dispatch", json!([handler, value]), host)
    }

    pub fn view_push(
        &mut self,
        view: u64,
        slot: u64,
        value: Value,
        host: &mut dyn Host,
    ) -> Result<Value, AppError> {
        self.render(view, "push", json!([slot, value]), host)
    }

    pub fn view_fail(
        &mut self,
        view: u64,
        slot: u64,
        message: &str,
        host: &mut dyn Host,
    ) -> Result<Value, AppError> {
        self.render(view, "fail", json!([slot, message]), host)
    }

    pub fn review(&mut self, view: u64, host: &mut dyn Host) -> Result<Review, AppError> {
        let app = self.app.as_ref();
        let files = app.map(|(_, app)| app.texts.clone()).unwrap_or_default();
        let found = self.within(view, Request::Review { view, files }, host)?;
        serde_json::from_value(found).map_err(|_| worker(UNEXPECTED))
    }

    pub fn close_view(&mut self, view: u64) {
        self.views.remove(&view);
        if self.views.is_empty() {
            self.stop();
        } else if self.process.is_some() {
            let _ = self.exchange(
                &Request::CloseView { view },
                own_time().deadline(),
                &mut || {},
            );
        }
    }

    pub fn lost_views(&mut self) -> bool {
        !self.views.is_empty() && !self.alive()
    }

    pub fn alive(&mut self) -> bool {
        self.ready && self.running()
    }

    fn render(
        &mut self,
        view: u64,
        method: &str,
        args: Value,
        host: &mut dyn Host,
    ) -> Result<Value, AppError> {
        let method = method.to_owned();
        self.within(view, Request::Render { view, method, args }, host)
    }

    fn within(
        &mut self,
        view: u64,
        request: Request,
        host: &mut dyn Host,
    ) -> Result<Value, AppError> {
        let mut watched = self.views.get_mut(&view).map(take).unwrap_or_default();
        let answer = self.request(request, &mut watched, host);
        if let Some(held) = self.views.get_mut(&view) {
            *held = watched;
        }
        answer
    }

    fn request(
        &mut self,
        request: Request,
        watched: &mut Watched,
        host: &mut dyn Host,
    ) -> Result<Value, AppError> {
        let mut time = own_time();
        if !self.alive() {
            if !self.views.is_empty() {
                return Err(stopped());
            }
            host.waits();
            self.reload(&time)?;
        }
        let is_call = matches!(request, Request::Call { .. });
        let (mut refused, mut usage) = (None, Usage::default());
        let mut reply = self.exchange(&request, time.deadline(), &mut || host.waits())?;
        loop {
            reply = match reply {
                Response::Ask { request } => {
                    let answer = match usage.answer(&request, watched, host, &mut time) {
                        Ok(value) => Request::Answer { value },
                        Err(error) => {
                            if is_call {
                                refused.get_or_insert_with(|| error.clone());
                            }
                            Request::Refuse(error)
                        }
                    };
                    self.exchange(&answer, time.deadline(), &mut || host.waits())?
                }
                Response::Value { value } => return refused.map_or(Ok(value), Err),
                Response::Error(error) if is_call => {
                    return Err(refused.unwrap_or(self.failed(error)));
                }
                Response::Error(error) => return Err(error),
                Response::Loaded { .. } | Response::Ended(_) => return Err(self.unexpected()),
            }
        }
    }

    fn reload(&mut self, time: &OwnTime) -> Result<LoadReport, AppError> {
        let (entry, app) = self.app.clone().ok_or_else(|| worker("no App is loaded"))?;
        if !self.running() {
            self.start()?;
        }
        match self.exchange(&Request::Load { entry, app }, time.deadline(), &mut || {})? {
            Response::Loaded { declaration, notes } => {
                self.ready = true;
                Ok(LoadReport { declaration, notes })
            }
            Response::Error(error) => Err(self.failed(error)),
            _ => Err(self.unexpected()),
        }
    }

    fn running(&mut self) -> bool {
        let process = self.process.as_mut();
        let running = process.is_some_and(|process| {
            !process.exit.lock().expect("worker exit").closed
                && matches!(process.child.try_wait(), Ok(None))
        });
        #[cfg(test)]
        if take(&mut self.ends_when_seen)
            && let Some(process) = &mut self.process
        {
            process.child.kill().unwrap();
            process.child.wait().unwrap();
        }
        running
    }

    fn start(&mut self) -> Result<(), AppError> {
        self.stop();
        self.process = Some(Process::start(
            &self.program,
            self.confinement,
            None,
            MAX_WORKER_RESPONSE_BYTES,
        )?);
        Ok(())
    }

    fn exchange(
        &mut self,
        request: &Request,
        deadline: Instant,
        waits: &mut dyn FnMut(),
    ) -> Result<Response, AppError> {
        let reply = self
            .try_exchange(request, deadline, waits)
            .inspect_err(|_| self.stop())?;
        Ok(match reply {
            Response::Ended(error) => {
                self.stop();
                Response::Error(error)
            }
            reply => reply,
        })
    }

    fn try_exchange(
        &self,
        request: &Request,
        deadline: Instant,
        waits: &mut dyn FnMut(),
    ) -> Result<Response, AppError> {
        if Instant::now() >= deadline {
            return Err(wall_clock_limit());
        }
        let frame = frame(request, MAX_WORKER_REQUEST_BYTES)?;
        let process = self.process.as_ref();
        let process = process.ok_or_else(stopped)?;
        let payload = process.exchange(frame, deadline, waits)?;
        serde_json::from_slice(&payload).map_err(|_| worker(UNEXPECTED))
    }

    fn stop(&mut self) {
        self.process = None;
        self.ready = false;
    }

    fn unexpected(&mut self) -> AppError {
        self.stop();
        worker(UNEXPECTED)
    }

    fn failed(&mut self, error: AppError) -> AppError {
        if error.kind() == AppErrorKind::Limit {
            self.ready = false;
        }
        error
    }
}

pub fn worker_program(executable: &Path) -> Result<PathBuf, AppError> {
    let program = executable.with_file_name(WORKER);
    if program.is_absolute() && program.symlink_metadata().is_ok_and(|file| file.is_file()) {
        Ok(program)
    } else {
        Err(worker(
            "Liquid cannot run Apps because its App worker is missing.",
        ))
    }
}

fn stopped() -> AppError {
    worker("the App worker stopped")
}

fn own_time() -> OwnTime {
    OwnTime::start(Duration::from_millis(WALL_CLOCK_LIMIT_MS))
}

fn wall_clock_limit() -> AppError {
    limit(format!(
        "App ran past the wall-clock limit of {WALL_CLOCK_LIMIT_MS} ms"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worker_that_ends_right_after_it_was_seen_alive_never_leaves_its_views_behind() {
        let script = std::env::temp_dir().join(format!("liquid-app-gap-{}", std::process::id()));
        let framed =
            [LOADED, VALUE].map(|reply| format!("\\0000\\0000\\0000\\0{:03o}{reply}", reply.len()));
        let body = format!(
            "#!/bin/sh\nhead -c 1 >/dev/null\nprintf '%b' '{}'\nexec cat >/dev/null\n",
            framed.concat()
        );
        std::fs::write(&script, body).unwrap();
        let run = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        std::fs::set_permissions(&script, run).unwrap();
        let mut worker = AppWorker::spawn(&script, Confinement::UnconfinedForTests).unwrap();
        worker.app = Some(("app.ts".into(), AppSource::default()));
        worker.views.insert(1, Watched::default());
        (worker.ready, worker.ends_when_seen) = (true, true);
        struct Silent;
        impl Host for Silent {
            fn request(&mut self, _: &Value) -> Result<Value, AppError> {
                Ok(Value::Null)
            }
        }
        for _ in 0..2 {
            let opened = worker.open_view(2, &mut Silent);
            assert_eq!(opened, Err(stopped()));
            assert!(worker.lost_views());
        }
        std::fs::remove_file(&script).unwrap();
    }

    const LOADED: &str = r#"{"status":"loaded","declaration":null,"notes":[]}"#;
    const VALUE: &str = r#"{"status":"value","value":1}"#;

    #[test]
    fn the_worker_is_found_only_beside_the_executable() {
        let root = std::env::temp_dir().join(format!("liquid-app-locate-{}", std::process::id()));
        let (bundle, debug) = (root.join("Liquid.app/Contents/MacOS"), root.join("debug"));
        for (executable, folder) in [
            (bundle.join("Liquid"), &bundle),
            (debug.join("liquid"), &debug),
        ] {
            std::fs::create_dir_all(folder).unwrap();
            assert!(super::worker_program(&executable).is_err());
            std::fs::write(folder.join(super::WORKER), b"").unwrap();
            let found = super::worker_program(&executable).unwrap();
            assert_eq!(found, folder.join(super::WORKER));
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
