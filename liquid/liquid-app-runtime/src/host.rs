use crate::{
    AppError, AppErrorKind, MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES, WALL_CLOCK_LIMIT_MS,
    protocol::{self, Request, Response},
    sandbox::{self, Confinement},
};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::{self, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, PartialEq)]
pub struct LoadReport {
    pub rebuilt: usize,
    pub declaration: Value,
}

pub trait Host {
    fn request(&mut self, request: &Value) -> Result<Value, AppError>;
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
        self.start_if_stopped()?;
        let mut budget = Duration::from_millis(WALL_CLOCK_LIMIT_MS);
        if !self.ready {
            self.reload(&mut budget)?;
        }
        let mut reply = self.exchange(
            &Request::Call {
                export: export.to_owned(),
                args: args.to_vec(),
            },
            &mut budget,
        )?;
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
                    reply = self.exchange(&answer, &mut budget)?;
                }
                Response::Value { value } => {
                    return match refused {
                        Some(error) => Err(error),
                        None => Ok(value),
                    };
                }
                Response::Error { kind, message } => {
                    self.note_failure(kind);
                    return Err(refused.unwrap_or_else(|| AppError::new(kind, message)));
                }
                Response::Loaded { .. } => return Err(unexpected()),
            }
        }
    }

    fn reload(&mut self, budget: &mut Duration) -> Result<(), AppError> {
        let (entry, files) = self
            .app
            .clone()
            .ok_or_else(|| AppError::new(AppErrorKind::Worker, "no App is loaded"))?;
        let request = Request::Load { entry, files };
        match self.exchange(&request, budget)? {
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
        if self.process.is_none() {
            self.start()?;
        }
        Ok(())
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
                match protocol::read_frame(&mut stdout, MAX_RESPONSE_BYTES) {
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
        let mut budget = Duration::from_millis(WALL_CLOCK_LIMIT_MS);
        match self.exchange(&request, &mut budget)? {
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

    fn exchange(&mut self, request: &Request, budget: &mut Duration) -> Result<Response, AppError> {
        let payload = serde_json::to_vec(request).map_err(|error| {
            AppError::new(
                AppErrorKind::Worker,
                format!("the request does not serialize: {error}"),
            )
        })?;
        if payload.len() > MAX_REQUEST_BYTES {
            return Err(AppError::new(
                AppErrorKind::Limit,
                format!("request exceeds the message limit of {MAX_REQUEST_BYTES} bytes"),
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
        let started = Instant::now();
        let received = process.responses.recv_timeout(*budget);
        *budget = budget.saturating_sub(started.elapsed());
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
                Err(AppError::new(
                    AppErrorKind::Limit,
                    format!(
                        "App did not answer within the wall-clock limit of {WALL_CLOCK_LIMIT_MS} ms"
                    ),
                ))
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
            format!("result exceeds the message limit of {MAX_RESPONSE_BYTES} bytes"),
        )
    } else {
        AppError::new(
            AppErrorKind::Worker,
            format!("the App worker's output is unreadable: {error}"),
        )
    }
}
