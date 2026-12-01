use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use liquid_app_runtime::{AppError, AppErrorKind, AppWorker, Host};
use liquid_core::{AppCall, BlockId, PageId};
use serde_json::{Value, json};

use crate::api::replica::{Inner, STOPPED, State, state_of};
use crate::api::workspace::message;
use crate::subscriptions::{AppQuery, Latest, Results};

const IDLE_CHECK: Duration = Duration::from_millis(250);

static NEXT_WATCH: AtomicI64 = AtomicI64::new(-1);

pub(crate) enum ViewMsg {
    Open {
        view: i64,
        page: PageId,
        block: BlockId,
        call: AppCall,
        deliver: Results,
    },
    Event {
        view: i64,
        handler: u64,
        value: Value,
    },
    Push {
        view: i64,
        slot: u64,
        outcome: Result<String, String>,
    },
    Confirm {
        view: i64,
        applied: u64,
    },
    Close {
        view: i64,
    },
}

pub(crate) fn spawn(shared: Weak<Mutex<Inner>>) -> Sender<ViewMsg> {
    let (sender, inbox) = mpsc::channel();
    let driver = Driver {
        shared,
        sender: sender.clone(),
        worker: None,
        views: HashMap::new(),
    };
    std::thread::Builder::new()
        .name("liquid-app-views".into())
        .spawn(move || driver.run(inbox))
        .ok();
    sender
}

struct Driver {
    shared: Weak<Mutex<Inner>>,
    sender: Sender<ViewMsg>,
    worker: Option<AppWorker>,
    views: HashMap<i64, ViewState>,
}

struct ViewState {
    page: PageId,
    block: BlockId,
    call: AppCall,
    latest: Latest,
    watches: HashMap<u64, i64>,
    received: HashMap<u64, u64>,
}

impl Driver {
    fn run(mut self, inbox: Receiver<ViewMsg>) {
        loop {
            match inbox.recv_timeout(IDLE_CHECK) {
                Ok(message) => self.handle(message),
                Err(RecvTimeoutError::Timeout) => {
                    if self.shared.upgrade().is_none() {
                        return;
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn handle(&mut self, message: ViewMsg) {
        match message {
            ViewMsg::Open {
                view,
                page,
                block,
                call,
                deliver,
            } => {
                self.views.insert(
                    view,
                    ViewState {
                        page,
                        block,
                        call,
                        latest: Latest::new(deliver),
                        watches: HashMap::new(),
                        received: HashMap::new(),
                    },
                );
                let outcome =
                    self.session(view, |worker, host| worker.open_view(view as u64, host));
                self.emit(view, outcome);
            }
            ViewMsg::Event {
                view,
                handler,
                value,
            } => {
                let outcome = self.session(view, |worker, host| {
                    worker.view_event(view as u64, handler, value, host)
                });
                self.emit(view, outcome);
            }
            ViewMsg::Push {
                view,
                slot,
                outcome,
            } => {
                let outcome = match outcome {
                    Ok(text) => {
                        let value = serde_json::from_str(&text).unwrap_or(Value::Null);
                        self.session(view, |worker, host| {
                            worker.view_push(view as u64, slot, value, host)
                        })
                    }
                    Err(error) => self.session(view, |worker, host| {
                        worker.view_fail(view as u64, slot, &error, host)
                    }),
                };
                self.emit(view, outcome);
                self.acknowledge(view, slot);
            }
            ViewMsg::Confirm { view, applied } => {
                let kept = self
                    .views
                    .get_mut(&view)
                    .is_none_or(|state| state.latest.confirm(applied));
                if !kept {
                    self.close(view);
                }
            }
            ViewMsg::Close { view } => self.close(view),
        }
    }

    fn session(
        &mut self,
        view: i64,
        run: impl FnOnce(&mut AppWorker, &mut dyn Host) -> Result<Value, AppError>,
    ) -> Result<Value, String> {
        let shared = self.shared.upgrade().ok_or_else(|| STOPPED.to_owned())?;
        let Some(mut state) = self.views.remove(&view) else {
            return Err("the App view is not open".into());
        };
        let outcome = self.worker_for(&shared, &state).and_then(|mut worker| {
            let outcome = {
                let mut host = ViewHost {
                    shared: &shared,
                    sender: &self.sender,
                    view,
                    state: &mut state,
                };
                run(&mut worker, &mut host).map_err(|error| error.message().to_owned())
            };
            self.worker = Some(worker);
            outcome
        });
        self.views.insert(view, state);
        outcome
    }

    fn worker_for(
        &mut self,
        shared: &Arc<Mutex<Inner>>,
        state: &ViewState,
    ) -> Result<AppWorker, String> {
        let (app, runtime) = {
            let mut inner = state_of(shared)?;
            inner
                .workspace
                .check_app_read(&state.call, &state.page, &state.block)
                .map_err(message)?;
            let app = inner
                .workspace
                .app(&state.page, &state.block)
                .map_err(message)?;
            let runtime = inner.workspace.app_runtime().map_err(message)?;
            (app, runtime)
        };
        let mut worker = match self.worker.take() {
            Some(worker) => worker,
            None => AppWorker::spawn(&runtime.program, runtime.confinement)
                .map_err(|error| error.message().to_owned())?,
        };
        if !worker.loads(&app.entry, &app.files) {
            worker
                .load(&app.entry, app.files)
                .map_err(|error| error.message().to_owned())?;
        }
        Ok(worker)
    }

    /// Applies each watched result at once, so the query may send the next one.
    fn acknowledge(&mut self, view: i64, slot: u64) {
        let Some(state) = self.views.get_mut(&view) else {
            return;
        };
        let Some(&subscription) = state.watches.get(&slot) else {
            return;
        };
        let received = state.received.entry(slot).or_insert(0);
        *received += 1;
        let received = *received;
        if let Some(shared) = self.shared.upgrade()
            && let Ok(mut inner) = state_of(&shared)
        {
            inner.confirm_query(subscription, received as i64);
        }
    }

    fn emit(&mut self, view: i64, outcome: Result<Value, String>) {
        let Some(state) = self.views.get_mut(&view) else {
            return;
        };
        let kept = state.latest.offer(outcome.map(|tree| tree.to_string()));
        if !kept {
            self.close(view);
        }
    }

    fn close(&mut self, view: i64) {
        let Some(state) = self.views.remove(&view) else {
            return;
        };
        if let Some(shared) = self.shared.upgrade()
            && let Ok(mut inner) = state_of(&shared)
        {
            for subscription in state.watches.values() {
                inner.close(*subscription);
            }
            inner.release_unfollowed();
        }
        if let Some(worker) = self.worker.as_mut() {
            worker.close_view(view as u64);
        }
        if self.views.is_empty() {
            self.worker = None;
        }
    }
}

struct ViewHost<'a, 'b> {
    shared: &'a Arc<Mutex<Inner>>,
    sender: &'a Sender<ViewMsg>,
    view: i64,
    state: &'b mut ViewState,
}

impl ViewHost<'_, '_> {
    fn watch(&mut self, request: &Value) -> Result<Value, AppError> {
        let slot = request["slot"]
            .as_u64()
            .ok_or_else(|| AppError::new(AppErrorKind::Worker, "a watch names no slot"))?;
        let query = request["name"]
            .as_str()
            .ok_or_else(|| AppError::new(AppErrorKind::Worker, "a watch names no query"))?
            .to_owned();
        let args = request["args"].clone();
        let subscription = NEXT_WATCH.fetch_sub(1, Ordering::Relaxed);
        let sender = self.sender.clone();
        let view = self.view;
        let deliver: Results = Box::new(move |outcome| {
            sender
                .send(ViewMsg::Push {
                    view,
                    slot,
                    outcome,
                })
                .is_ok()
        });
        let mut inner =
            state_of(self.shared).map_err(|error| AppError::new(AppErrorKind::Worker, error))?;
        if let Some(previous) = self.state.watches.insert(slot, subscription) {
            inner.close(previous);
        }
        self.state.received.insert(slot, 0);
        inner
            .follow_query(
                subscription,
                AppQuery::new(
                    self.state.page.clone(),
                    self.state.block.clone(),
                    query,
                    args,
                    self.state.call.clone(),
                    deliver,
                ),
            )
            .map_err(|error| AppError::new(AppErrorKind::Worker, error))?;
        Ok(json!({"pending": true}))
    }

    fn action(&mut self, request: &Value) -> Result<Value, AppError> {
        let action = request["name"]
            .as_str()
            .ok_or_else(|| AppError::new(AppErrorKind::Worker, "an action names no action"))?
            .to_owned();
        let args = request["args"].clone();
        let mut inner =
            state_of(self.shared).map_err(|error| AppError::new(AppErrorKind::Worker, error))?;
        run_view_action(&mut inner, self.state, &action, args)
    }
}

fn run_view_action(
    inner: &mut State<'_>,
    state: &ViewState,
    action: &str,
    args: Value,
) -> Result<Value, AppError> {
    let run = inner
        .workspace
        .run_action(&state.page, &state.block, &state.call, action, args);
    inner.release_unfollowed();
    match run {
        Ok(run) => {
            if let Some(applied) = &run.applied {
                inner.notify(&applied.changed);
            }
            Ok(run.value)
        }
        Err(error) => Err(AppError::new(AppErrorKind::Run, message(error))),
    }
}

impl Host for ViewHost<'_, '_> {
    fn request(&mut self, request: &Value) -> Result<Value, AppError> {
        match request["op"].as_str() {
            Some("watch") => self.watch(request),
            Some("action") => self.action(request),
            _ => Err(AppError::new(
                AppErrorKind::Run,
                "a view reads its data through its queries",
            )),
        }
    }
}
