use crate::{
    AppError, AppErrorKind, MAX_WORKER_REQUEST_BYTES, MAX_WORKER_RESPONSE_BYTES,
    WALL_CLOCK_LIMIT_MS,
    protocol::{self, Request, Response},
    sandbox::{self, Confinement},
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    io::{self, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::{Duration, Instant},
};

const WORKER: &str = "liquid-app-worker";

#[derive(Debug, Clone, PartialEq)]
pub struct LoadReport {
    pub rebuilt: usize,
    pub declaration: Value,
}

pub trait Host {
    fn request(&mut self, request: &Value) -> Result<Value, AppError>;
}

pub enum ViewRequest {
    Watch {
        slot: u64,
        name: String,
        args: Value,
    },
    Action {
        name: String,
        args: Value,
    },
}

impl ViewRequest {
    pub fn parse(request: &Value) -> Result<Self, AppError> {
        match request["op"].as_str() {
            Some("watch") => Ok(Self::Watch {
                slot: request["slot"]
                    .as_u64()
                    .ok_or_else(|| AppError::new(AppErrorKind::Worker, "a watch names no slot"))?,
                name: request["name"]
                    .as_str()
                    .ok_or_else(|| AppError::new(AppErrorKind::Worker, "a watch names no query"))?
                    .to_owned(),
                args: request["args"].clone(),
            }),
            Some("action") => Ok(Self::Action {
                name: request["name"]
                    .as_str()
                    .ok_or_else(|| {
                        AppError::new(AppErrorKind::Worker, "an action names no action")
                    })?
                    .to_owned(),
                args: request["args"].clone(),
            }),
            _ => Err(AppError::new(
                AppErrorKind::Run,
                "a view reads its data through its queries",
            )),
        }
    }
}

pub struct NoHost;

impl Host for NoHost {
    fn request(&mut self, _: &Value) -> Result<Value, AppError> {
        Err(AppError::new(
            AppErrorKind::Run,
            "the App has no host to read from",
        ))
    }
}

pub struct AppWorker {
    program: PathBuf,
    confinement: Confinement,
    process: Option<Process>,
    app: Option<(String, BTreeMap<String, String>)>,
    ready: bool,
    views: BTreeSet<u64>,
}

struct Process {
    child: Child,
    requests: Sender<Vec<u8>>,
    responses: Receiver<Result<Vec<u8>, AppError>>,
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl AppWorker {
    pub fn spawn(program: &Path, confinement: Confinement) -> Result<Self, AppError> {
        let program = program.canonicalize().map_err(|error| {
            AppError::new(
                AppErrorKind::Worker,
                format!("the App worker is unavailable: {error}"),
            )
        })?;
        let mut worker = Self {
            program,
            confinement,
            process: None,
            app: None,
            ready: false,
            views: BTreeSet::new(),
        };
        worker.start()?;
        Ok(worker)
    }

    pub fn pid(&self) -> Option<u32> {
        self.process.as_ref().map(|process| process.child.id())
    }

    pub fn load(
        &mut self,
        entry: &str,
        files: BTreeMap<String, String>,
    ) -> Result<LoadReport, AppError> {
        self.start_if_stopped()?;
        let report = self.send_load(entry, &files)?;
        self.app = Some((entry.to_owned(), files));
        Ok(report)
    }

    pub fn loads(&self, entry: &str, files: &BTreeMap<String, String>) -> bool {
        matches!(&self.app, Some((loaded, held)) if loaded == entry && held == files)
    }

    pub fn call(&mut self, export: &str, args: &[Value]) -> Result<Value, AppError> {
        self.call_with(export, args, &mut NoHost)
    }

    pub fn call_with(
        &mut self,
        export: &str,
        args: &[Value],
        host: &mut dyn Host,
    ) -> Result<Value, AppError> {
        self.request_with(
            Request::Call {
                export: export.to_owned(),
                args: args.to_vec(),
            },
            host,
        )
    }

    pub fn open_view(&mut self, view: u64, host: &mut dyn Host) -> Result<Value, AppError> {
        let tree = self.request_with(Request::OpenView { view }, host)?;
        self.views.insert(view);
        Ok(tree)
    }

    pub fn view_event(
        &mut self,
        view: u64,
        handler: u64,
        value: Value,
        host: &mut dyn Host,
    ) -> Result<Value, AppError> {
        self.request_with(
            Request::ViewEvent {
                view,
                handler,
                value,
            },
            host,
        )
    }

    pub fn view_push(
        &mut self,
        view: u64,
        slot: u64,
        value: Value,
        host: &mut dyn Host,
    ) -> Result<Value, AppError> {
        self.request_with(Request::ViewPush { view, slot, value }, host)
    }

    pub fn view_fail(
        &mut self,
        view: u64,
        slot: u64,
        message: &str,
        host: &mut dyn Host,
    ) -> Result<Value, AppError> {
        self.request_with(
            Request::ViewFail {
                view,
                slot,
                message: message.to_owned(),
            },
            host,
        )
    }

    pub fn close_view(&mut self, view: u64) {
        self.views.remove(&view);
        if self.views.is_empty() {
            self.stop();
        } else if self.process.is_some() {
            let _ = self.exchange(&Request::CloseView { view }, wall_clock_deadline());
        }
    }

    fn request_with(&mut self, request: Request, host: &mut dyn Host) -> Result<Value, AppError> {
        self.start_if_stopped()?;
        let deadline = wall_clock_deadline();
        if !self.ready {
            self.reload(deadline)?;
        }
        let is_call = matches!(request, Request::Call { .. });
        let mut reply = self.exchange(&request, deadline)?;
        let mut refused: Option<AppError> = None;
        loop {
            match reply {
                Response::Ask { request } => {
                    let answer = match host.request(&request) {
                        Ok(value) => Request::Answer { value },
                        Err(error) => {
                            let answer = Request::Refuse {
                                kind: error.kind(),
                                message: error.message().to_owned(),
                            };
                            refused.get_or_insert(error);
                            answer
                        }
                    };
                    let sent = if Instant::now() < deadline {
                        self.exchange(&answer, deadline)
                    } else {
                        Err(wall_clock_limit())
                    };
                    reply = match sent {
                        Ok(reply) => reply,
                        Err(error) => {
                            self.stop();
                            return Err(error);
                        }
                    };
                }
                Response::Value { value } => {
                    return match refused {
                        Some(error) => Err(error),
                        None => Ok(value),
                    };
                }
                Response::Rendered { tree } => {
                    return match refused {
                        Some(error) if is_call => Err(error),
                        _ => Ok(tree),
                    };
                }
                Response::Error { kind, message } => {
                    if is_call {
                        self.note_failure(kind);
                    }
                    return Err(match refused {
                        Some(error) if is_call => error,
                        _ => AppError::new(kind, message),
                    });
                }
                Response::Loaded { .. } => return Err(unexpected()),
            }
        }
    }

    fn reload(&mut self, deadline: Instant) -> Result<(), AppError> {
        let (entry, files) = self
            .app
            .clone()
            .ok_or_else(|| AppError::new(AppErrorKind::Worker, "no App is loaded"))?;
        let request = Request::Load { entry, files };
        match self.exchange(&request, deadline)? {
            Response::Loaded { .. } => {
                self.ready = true;
                Ok(())
            }
            Response::Error { kind, message } => {
                self.note_failure(kind);
                Err(AppError::new(kind, message))
            }
            _ => Err(unexpected()),
        }
    }

    fn start_if_stopped(&mut self) -> Result<(), AppError> {
        if !self.running() {
            self.start()?;
        }
        Ok(())
    }

    fn running(&mut self) -> bool {
        self.process
            .as_mut()
            .is_some_and(|process| matches!(process.child.try_wait(), Ok(None)))
    }

    pub fn lost_views(&mut self) -> bool {
        !self.views.is_empty() && (!self.ready || !self.running())
    }

    fn start(&mut self) -> Result<(), AppError> {
        let mut command = sandbox::command(&self.program, self.confinement)?;
        command
            .env_clear()
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        let mut child = command.spawn().map_err(|error| {
            AppError::new(
                AppErrorKind::Worker,
                format!("the App worker did not start: {error}"),
            )
        })?;
        let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(AppError::new(
                AppErrorKind::Worker,
                "the App worker has no pipes",
            ));
        };
        let (requests, frames) = mpsc::channel::<Vec<u8>>();
        thread::spawn(move || {
            for frame in frames {
                if stdin
                    .write_all(&frame)
                    .and_then(|()| stdin.flush())
                    .is_err()
                {
                    break;
                }
            }
        });
        let (responses, received) = mpsc::channel();
        thread::spawn(move || {
            let mut stdout = BufReader::new(stdout);
            loop {
                match protocol::read_frame(&mut stdout, MAX_WORKER_RESPONSE_BYTES) {
                    Ok(Some(payload)) => {
                        if responses.send(Ok(payload)).is_err() {
                            break;
                        }
                    }
                    Ok(None) => break,
                    Err(error) => {
                        let _ = responses.send(Err(frame_error(error)));
                        break;
                    }
                }
            }
        });
        self.process = Some(Process {
            child,
            requests,
            responses: received,
        });
        self.ready = false;
        Ok(())
    }

    fn send_load(
        &mut self,
        entry: &str,
        files: &BTreeMap<String, String>,
    ) -> Result<LoadReport, AppError> {
        let request = Request::Load {
            entry: entry.to_owned(),
            files: files.clone(),
        };
        match self.exchange(&request, wall_clock_deadline())? {
            Response::Loaded {
                rebuilt,
                declaration,
            } => {
                self.ready = true;
                Ok(LoadReport {
                    rebuilt,
                    declaration,
                })
            }
            Response::Error { kind, message } => {
                self.note_failure(kind);
                Err(AppError::new(kind, message))
            }
            _ => Err(unexpected()),
        }
    }

    fn exchange(&mut self, request: &Request, deadline: Instant) -> Result<Response, AppError> {
        let payload = serde_json::to_vec(request).map_err(|error| {
            AppError::new(
                AppErrorKind::Worker,
                format!("the request does not serialize: {error}"),
            )
        })?;
        if payload.len() > MAX_WORKER_REQUEST_BYTES {
            return Err(AppError::new(
                AppErrorKind::Limit,
                format!("request exceeds the message limit of {MAX_WORKER_REQUEST_BYTES} bytes"),
            ));
        }
        let mut frame = (payload.len() as u32).to_be_bytes().to_vec();
        frame.extend_from_slice(&payload);
        let Some(process) = self.process.as_ref() else {
            return Err(AppError::new(
                AppErrorKind::Worker,
                "the App worker is not running",
            ));
        };
        if process.requests.send(frame).is_err() {
            self.stop();
            return Err(AppError::new(
                AppErrorKind::Worker,
                "the App worker stopped",
            ));
        }
        let received = process
            .responses
            .recv_timeout(deadline.saturating_duration_since(Instant::now()));
        match received {
            Ok(Ok(payload)) => match serde_json::from_slice(&payload) {
                Ok(response) => Ok(response),
                Err(_) => {
                    self.stop();
                    Err(unexpected())
                }
            },
            Ok(Err(error)) => {
                self.stop();
                Err(error)
            }
            Err(RecvTimeoutError::Timeout) => {
                self.stop();
                Err(wall_clock_limit())
            }
            Err(RecvTimeoutError::Disconnected) => {
                self.stop();
                Err(AppError::new(
                    AppErrorKind::Worker,
                    "the App worker stopped",
                ))
            }
        }
    }

    fn stop(&mut self) {
        self.process = None;
        self.ready = false;
    }

    fn note_failure(&mut self, kind: AppErrorKind) {
        if kind == AppErrorKind::Limit {
            self.ready = false;
        }
    }
}

pub fn worker_program(executable: &Path) -> Result<PathBuf, AppError> {
    let directory = executable.parent().unwrap_or(Path::new(""));
    if in_app_bundle(directory) {
        let worker = directory.join(WORKER);
        return if worker.is_file() {
            Ok(worker)
        } else {
            Err(AppError::new(
                AppErrorKind::Worker,
                format!(
                    "the App worker is missing from the app bundle: {}",
                    worker.display()
                ),
            ))
        };
    }
    let profile = match directory.file_name() {
        Some(name) if name == OsStr::new("deps") => directory.parent().unwrap_or(directory),
        _ => directory,
    };
    Ok(profile.join(WORKER))
}

fn in_app_bundle(directory: &Path) -> bool {
    let contents = directory.parent();
    directory.file_name() == Some(OsStr::new("MacOS"))
        && contents.and_then(Path::file_name) == Some(OsStr::new("Contents"))
        && contents.and_then(Path::parent).and_then(Path::extension) == Some(OsStr::new("app"))
}

fn wall_clock_deadline() -> Instant {
    Instant::now() + Duration::from_millis(WALL_CLOCK_LIMIT_MS)
}

fn wall_clock_limit() -> AppError {
    AppError::new(
        AppErrorKind::Limit,
        format!("App ran past the wall-clock limit of {WALL_CLOCK_LIMIT_MS} ms"),
    )
}

fn unexpected() -> AppError {
    AppError::new(
        AppErrorKind::Worker,
        "the App worker sent an unexpected response",
    )
}

fn frame_error(error: io::Error) -> AppError {
    if error.kind() == io::ErrorKind::InvalidData {
        AppError::new(
            AppErrorKind::Limit,
            format!("result exceeds the message limit of {MAX_WORKER_RESPONSE_BYTES} bytes"),
        )
    } else {
        AppError::new(
            AppErrorKind::Worker,
            format!("the App worker's output is unreadable: {error}"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::worker_program;
    use crate::AppErrorKind;
    use std::{
        fs,
        path::{Path, PathBuf},
    };

    fn fresh_root(name: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("liquid-app-locate-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("the root is created");
        root
    }

    fn touch(path: &Path) {
        fs::create_dir_all(path.parent().expect("a parent")).expect("the folder is created");
        fs::write(path, b"worker").expect("the file is written");
    }

    #[test]
    fn a_running_app_finds_its_worker_beside_it_in_its_bundle() {
        let root = fresh_root("bundle");
        let macos = root.join("Liquid.app/Contents/MacOS");
        touch(&macos.join("liquid-app-worker"));
        let found = worker_program(&macos.join("Liquid")).expect("the bundled worker is found");
        fs::remove_dir_all(&root).expect("the root is removed");
        assert_eq!(found, macos.join("liquid-app-worker"));
    }

    #[test]
    fn a_bundle_without_its_worker_is_refused_and_no_dev_worker_is_used() {
        let root = fresh_root("missing");
        let macos = root.join("Liquid.app/Contents/MacOS");
        touch(&macos.join("Liquid"));
        touch(&root.join("target/debug/liquid-app-worker"));
        let error = worker_program(&macos.join("Liquid")).expect_err("the worker is missing");
        fs::remove_dir_all(&root).expect("the root is removed");
        assert_eq!(error.kind(), AppErrorKind::Worker);
    }

    #[test]
    fn a_test_or_dev_executable_finds_the_cargo_worker_of_its_profile() {
        let root = fresh_root("dev");
        let debug = root.join("target/debug");
        let cases = [
            (
                debug.join("deps/liquid_core-1a2b"),
                debug.join("liquid-app-worker"),
            ),
            (debug.join("liquid"), debug.join("liquid-app-worker")),
            (
                root.join("MacOS/liquid"),
                root.join("MacOS/liquid-app-worker"),
            ),
        ];
        let found: Vec<PathBuf> = cases
            .iter()
            .map(|(executable, _)| worker_program(executable).expect("a dev worker path"))
            .collect();
        fs::remove_dir_all(&root).expect("the root is removed");
        for ((_, expected), found) in cases.iter().zip(found) {
            assert_eq!(&found, expected);
        }
    }
}
