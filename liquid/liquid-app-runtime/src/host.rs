use crate::{
    AppError, AppErrorKind, AppSource, MAX_WORKER_REQUEST_BYTES, MAX_WORKER_RESPONSE_BYTES,
    WALL_CLOCK_LIMIT_MS,
    error::{limit, run, worker},
    own_time::OwnTime,
    protocol::{Request, Response},
    sandbox::SEATBELT_PROFILE,
    usage::Usage,
};
use confined_worker::{Confinement, Failure, Launch, Process, frame, resolved, shipped_program};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    process::Stdio,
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
    views: BTreeSet<u64>,
}

impl AppWorker {
    pub fn spawn(program: &Path, confinement: Confinement) -> Result<Self, AppError> {
        let mut this = Self {
            program: resolved(program)?,
            confinement,
            process: None,
            app: None,
            ready: false,
            views: BTreeSet::new(),
        };
        this.start()?;
        Ok(this)
    }

    pub fn pid(&self) -> Option<u32> {
        self.process.as_ref().map(Process::id)
    }

    pub fn load(&mut self, entry: &str, app: impl Into<AppSource>) -> Result<LoadReport, AppError> {
        let previous = self.app.replace((entry.to_owned(), app.into()));
        self.ready = false;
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
        self.request(Request::Call { export, args }, host)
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
        let tree = self.request(Request::OpenView { view, failed }, host)?;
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
        let found = self.request(Request::Review { view, files }, host)?;
        serde_json::from_value(found).map_err(|_| worker(UNEXPECTED))
    }

    pub fn close_view(&mut self, view: u64) {
        self.views.remove(&view);
        if self.views.is_empty() {
            self.stop();
        } else if self.process.is_some() {
            let _ = self.exchange(&Request::CloseView { view }, own_time().deadline());
        }
    }

    pub fn lost_views(&mut self) -> bool {
        !self.views.is_empty() && (!self.ready || !self.running())
    }

    fn render(
        &mut self,
        view: u64,
        method: &str,
        args: Value,
        host: &mut dyn Host,
    ) -> Result<Value, AppError> {
        let method = method.to_owned();
        self.request(Request::Render { view, method, args }, host)
    }

    fn request(&mut self, request: Request, host: &mut dyn Host) -> Result<Value, AppError> {
        let mut time = own_time();
        if !self.ready || !self.running() {
            self.reload(&time)?;
        }
        let is_call = matches!(request, Request::Call { .. });
        let (mut refused, mut usage) = (None, Usage::default());
        let mut reply = self.exchange(&request, time.deadline())?;
        loop {
            reply = match reply {
                Response::Ask { request } => {
                    let answer = match usage.answer(&request, host, &mut time) {
                        Ok(value) => Request::Answer { value },
                        Err(error) => {
                            if is_call {
                                refused.get_or_insert_with(|| error.clone());
                            }
                            Request::Refuse(error)
                        }
                    };
                    self.exchange(&answer, time.deadline())?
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
        match self.exchange(&Request::Load { entry, app }, time.deadline())? {
            Response::Loaded { declaration, notes } => {
                self.ready = true;
                Ok(LoadReport { declaration, notes })
            }
            Response::Error(error) => Err(self.failed(error)),
            _ => Err(self.unexpected()),
        }
    }

    fn running(&self) -> bool {
        self.process.as_ref().is_some_and(Process::running)
    }

    fn start(&mut self) -> Result<(), AppError> {
        self.stop();
        self.process = Some(start(
            &self.program,
            self.confinement,
            None,
            MAX_WORKER_RESPONSE_BYTES,
        )?);
        Ok(())
    }

    fn exchange(&mut self, request: &Request, deadline: Instant) -> Result<Response, AppError> {
        let reply = self
            .try_exchange(request, deadline)
            .inspect_err(|_| self.stop())?;
        Ok(match reply {
            Response::Ended(error) => {
                self.stop();
                Response::Error(error)
            }
            reply => reply,
        })
    }

    fn try_exchange(&self, request: &Request, deadline: Instant) -> Result<Response, AppError> {
        if Instant::now() >= deadline {
            return Err(wall_clock_limit());
        }
        let frame = frame(request, MAX_WORKER_REQUEST_BYTES)?;
        let process = self.process.as_ref();
        let process = process.ok_or_else(|| worker("the App worker stopped"))?;
        let payload = process.exchange(frame, deadline)?;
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
    Ok(shipped_program(executable, "MacOS", WORKER)?)
}

pub(crate) fn start(
    program: &Path,
    confinement: Confinement,
    flag: Option<&str>,
    max_response: usize,
) -> Result<Process, AppError> {
    Ok(Process::start(Launch {
        program,
        profile: SEATBELT_PROFILE,
        confinement,
        flag,
        stderr: Stdio::null(),
        max_response,
    })?)
}

impl From<Failure> for AppError {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::NotStarted(reason) => worker(format!("the App worker cannot run: {reason}")),
            Failure::Channel(reason) => worker(format!("the App channel failed: {reason}")),
            Failure::TooBig(max) => limit(format!("a message exceeds the limit of {max} bytes")),
            Failure::TimedOut => wall_clock_limit(),
            Failure::Stopped => worker("the App worker stopped"),
        }
    }
}

fn own_time() -> OwnTime {
    OwnTime::start(Duration::from_millis(WALL_CLOCK_LIMIT_MS))
}

fn wall_clock_limit() -> AppError {
    limit(format!(
        "App ran past the wall-clock limit of {WALL_CLOCK_LIMIT_MS} ms"
    ))
}
