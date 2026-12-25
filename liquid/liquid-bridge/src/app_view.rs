use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, Weak};
use std::thread::JoinHandle;

use liquid_app_runtime::{AppError, AppErrorKind, AppWorker, Host, ViewRequest};
use liquid_core::{AppBlock, AppCall, AppRuntime, BlockId, PageId};
use serde_json::{Value, json};

use crate::message::message;
use crate::state::{Inner, STOPPED, State, open_state, state_of};
use crate::subscriptions::{AppQuery, Delivery, Latest, Results, ViewOutcome};

const REOPEN_ATTEMPTS: u8 = 2;

static NEXT_WATCH: AtomicI64 = AtomicI64::new(-1);

pub(crate) enum ViewMsg {
    Open {
        view: i64,
        page: PageId,
        block: BlockId,
        call: Box<AppCall>,
        deliver: Delivery<ViewOutcome>,
    },
    Event {
        view: i64,
        handler: u64,
        value: Value,
    },
    Push {
        view: i64,
        subscription: i64,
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
    Changed,
    Shutdown,
    #[cfg(test)]
    Crash {
        after_actions: usize,
    },
}

pub(crate) struct ViewThread {
    pub(crate) sender: Sender<ViewMsg>,
    pub(crate) thread: JoinHandle<()>,
}

pub(crate) fn spawn(shared: Weak<Mutex<Inner>>) -> std::io::Result<ViewThread> {
    let (sender, inbox) = mpsc::channel();
    let driver = Driver {
        shared,
        sender: sender.clone(),
        worker: None,
        views: HashMap::new(),
        #[cfg(test)]
        crash_after: None,
    };
    let thread = std::thread::Builder::new()
        .name("liquid-app-views".into())
        .spawn(move || driver.run(inbox))?;
    Ok(ViewThread { sender, thread })
}

struct Driver {
    shared: Weak<Mutex<Inner>>,
    sender: Sender<ViewMsg>,
    worker: Option<AppWorker>,
    views: HashMap<i64, ViewState>,
    #[cfg(test)]
    crash_after: Option<usize>,
}

struct ViewState {
    page: PageId,
    block: BlockId,
    call: AppCall,
    latest: Latest<ViewOutcome>,
    watches: HashMap<u64, i64>,
    received: HashMap<u64, u64>,
    refused: Option<String>,
    done: usize,
    failed: Option<(AppError, ViewOutcome)>,
    stopped: Option<String>,
}

impl ViewState {
    fn failure(&mut self, error: AppError) -> ViewOutcome {
        let failure = match (self.failed.take(), self.refused.take(), self.done) {
            (Some((first, told)), _, 0) if first == error => told,
            (_, Some(refusal), _) if error.kind() == AppErrorKind::Run => {
                ViewOutcome::Refused(refusal)
            }
            (_, _, 0) => ViewOutcome::Crashed(error.message().to_owned()),
            (_, _, done) => ViewOutcome::Crashed(format!("{error}; actions done before: {done}")),
        };
        self.failed = Some((error, failure.clone()));
        failure
    }
}

enum Turn {
    Answered(Result<Value, ViewOutcome>),
    Reloaded,
}

impl Driver {
    fn run(mut self, inbox: Receiver<ViewMsg>) {
        while let Ok(message) = inbox.recv() {
            let stop = matches!(message, ViewMsg::Shutdown);
            self.handle(message);
            if stop {
                break;
            }
        }
        let views: Vec<i64> = self.views.keys().copied().collect();
        for view in views {
            self.close(view);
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
                        call: *call,
                        latest: Latest::new(deliver),
                        watches: HashMap::new(),
                        received: HashMap::new(),
                        refused: None,
                        done: 0,
                        failed: None,
                        stopped: None,
                    },
                );
                self.act(view, |worker, host| worker.open_view(view as u64, host));
            }
            ViewMsg::Event {
                view,
                handler,
                value,
            } => {
                if let Some(state) = self.views.get_mut(&view)
                    && value["ran"].as_u64() > Some(0)
                {
                    state.stopped = None;
                }
                self.act(view, |worker, host| {
                    worker.view_event(view as u64, handler, value, host)
                });
            }
            ViewMsg::Push {
                view,
                subscription,
                slot,
                outcome,
            } => {
                if self
                    .views
                    .get(&view)
                    .and_then(|state| state.watches.get(&slot))
                    != Some(&subscription)
                {
                    return;
                }
                self.acknowledge(view, slot);
                match outcome {
                    Ok(text) => {
                        let value = serde_json::from_str(&text).unwrap_or(Value::Null);
                        self.act(view, |worker, host| {
                            worker.view_push(view as u64, slot, value, host)
                        });
                    }
                    Err(error) => {
                        let text = error.clone();
                        self.act_with(view, Some(error), |worker, host| {
                            worker.view_fail(view as u64, slot, &text, host)
                        });
                    }
                }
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
            ViewMsg::Changed => self.refresh(),
            ViewMsg::Close { view } => self.close(view),
            ViewMsg::Shutdown => {}
            #[cfg(test)]
            ViewMsg::Crash { after_actions } if after_actions > 0 => {
                self.crash_after = Some(after_actions);
            }
            #[cfg(test)]
            ViewMsg::Crash { .. } => {
                if let Some(pid) = self.worker.as_ref().and_then(AppWorker::pid) {
                    kill(pid);
                }
            }
        }
    }

    fn act(
        &mut self,
        view: i64,
        run: impl FnOnce(&mut AppWorker, &mut dyn Host) -> Result<Value, AppError>,
    ) {
        self.act_with(view, None, run);
    }

    fn act_with(
        &mut self,
        view: i64,
        refused: Option<String>,
        run: impl FnOnce(&mut AppWorker, &mut dyn Host) -> Result<Value, AppError>,
    ) {
        match self.session(view, refused, run) {
            Turn::Answered(outcome) => {
                let failure = match &outcome {
                    Err(ViewOutcome::Crashed(message)) => Some(message.clone()),
                    _ => None,
                };
                self.emit(view, outcome);
                if self.worker.as_mut().is_some_and(AppWorker::lost_views) {
                    if let Some(state) = self.views.get_mut(&view) {
                        state.stopped = failure.or(state.stopped.take());
                    }
                    self.reopen_all();
                }
            }
            Turn::Reloaded => self.reopen_all(),
        }
    }

    fn refresh(&mut self) {
        let views: Vec<i64> = self.views.keys().copied().collect();
        for view in views {
            match self.session(view, None, |_, _| Ok(Value::Null)) {
                Turn::Answered(Ok(_)) => {}
                Turn::Answered(Err(failure)) => {
                    self.release_watches(view);
                    self.emit(view, Err(failure));
                }
                Turn::Reloaded => {
                    self.reopen_all();
                    return;
                }
            }
        }
    }

    fn reopen_all(&mut self) {
        self.reopen(REOPEN_ATTEMPTS);
    }

    fn reopen(&mut self, attempts: u8) {
        let views: Vec<i64> = self.views.keys().copied().collect();
        for view in views {
            self.release_watches(view);
            let stopped = self
                .views
                .get(&view)
                .and_then(|state| state.stopped.clone());
            match self.session(view, None, |worker, host| {
                worker.reopen_view(view as u64, stopped, host)
            }) {
                Turn::Answered(outcome) => self.emit(view, outcome),
                Turn::Reloaded if attempts > 0 => return self.reopen(attempts - 1),
                Turn::Reloaded => {}
            }
        }
    }

    fn session(
        &mut self,
        view: i64,
        refused: Option<String>,
        run: impl FnOnce(&mut AppWorker, &mut dyn Host) -> Result<Value, AppError>,
    ) -> Turn {
        let Some(shared) = self.shared.upgrade() else {
            return Turn::Answered(Err(ViewOutcome::Crashed(STOPPED.to_owned())));
        };
        let Some(mut state) = self.views.remove(&view) else {
            return Turn::Answered(Err(ViewOutcome::Crashed("the App view is not open".into())));
        };
        state.refused = refused;
        state.done = 0;
        let turn = match checked_app(&shared, &state) {
            Err(failure) => Turn::Answered(Err(failure)),
            Ok((app, runtime)) => {
                let worker = self
                    .worker
                    .take()
                    .and_then(|mut worker| (!worker.lost_views()).then_some(worker));
                match worker_for(app, runtime, worker) {
                    Err(failure) => Turn::Answered(Err(failure)),
                    Ok((worker, true)) => {
                        self.worker = Some(worker);
                        Turn::Reloaded
                    }
                    Ok((mut worker, false)) => {
                        let outcome = {
                            let mut host = ViewHost {
                                shared: &shared,
                                sender: &self.sender,
                                view,
                                state: &mut state,
                                queries: None,
                                #[cfg(test)]
                                crash: self.crash_after.zip(worker.pid()),
                            };
                            run(&mut worker, &mut host)
                        };
                        self.worker = Some(worker);
                        Turn::Answered(outcome.map_err(|error| state.failure(error)))
                    }
                }
            }
        };
        self.views.insert(view, state);
        turn
    }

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

    fn emit(&mut self, view: i64, outcome: Result<Value, ViewOutcome>) {
        let Some(state) = self.views.get_mut(&view) else {
            return;
        };
        if outcome.is_ok() {
            state.failed = None;
        }
        let outcome = match outcome {
            Ok(tree) if tree["type"] == "same" => return,
            Ok(frame) if frame["type"] == "frame" => joined(frame, state.latest.waiting()),
            Ok(tree) => ViewOutcome::Tree(Arc::new(tree)),
            Err(failure) => failure,
        };
        let kept = state.latest.offer(outcome);
        if !kept {
            self.close(view);
        }
    }

    fn release_watches(&mut self, view: i64) {
        let subscriptions: Vec<i64> = match self.views.get_mut(&view) {
            Some(state) => {
                state.received.clear();
                state
                    .watches
                    .drain()
                    .map(|(_, subscription)| subscription)
                    .collect()
            }
            None => return,
        };
        if let Some(shared) = self.shared.upgrade()
            && let Ok(mut inner) = state_of(&shared)
        {
            for subscription in subscriptions {
                inner.close(subscription);
            }
            inner.release_unfollowed();
        }
    }

    fn close(&mut self, view: i64) {
        self.release_watches(view);
        self.views.remove(&view);
        if let Some(worker) = self.worker.as_mut() {
            worker.close_view(view as u64);
        }
        if self.views.is_empty() {
            self.worker = None;
        }
    }
}

pub(crate) fn joined(frame: Value, waiting: Option<ViewOutcome>) -> ViewOutcome {
    match waiting {
        Some(ViewOutcome::Tree(held)) => {
            ViewOutcome::Tree(Arc::new(merged(frame, Arc::unwrap_or_clone(held))))
        }
        Some(failure) if frame["tree"].is_null() => failure,
        _ => ViewOutcome::Tree(Arc::new(frame)),
    }
}

pub(crate) fn merged(mut frame: Value, mut held: Value) -> Value {
    let framed = held["type"] == "frame";
    if framed && frame["canvas"].is_null() {
        for name in ["canvas", "draw", "turn"] {
            frame[name] = held[name].take();
        }
    }
    if frame["tree"].is_null() {
        frame["tree"] = if framed { held["tree"].take() } else { held };
    }
    frame
}

fn checked_app(
    shared: &Arc<Mutex<Inner>>,
    state: &ViewState,
) -> Result<(AppBlock, AppRuntime), ViewOutcome> {
    let mut inner = state_of(shared).map_err(ViewOutcome::Crashed)?;
    inner
        .workspace
        .check_app_read(&state.call, &state.page, &state.block)
        .map_err(|error| ViewOutcome::Refused(message(error)))?;
    let app = inner
        .workspace
        .app(&state.page, &state.block)
        .map_err(|error| ViewOutcome::Crashed(message(error)))?;
    let runtime = inner
        .workspace
        .app_runtime()
        .map_err(|error| ViewOutcome::Crashed(message(error)))?;
    Ok((app, runtime))
}

fn worker_for(
    app: AppBlock,
    runtime: AppRuntime,
    worker: Option<AppWorker>,
) -> Result<(AppWorker, bool), ViewOutcome> {
    let mut worker = match worker {
        Some(worker) => worker,
        None => AppWorker::spawn(&runtime.program, runtime.confinement)
            .map_err(|error| ViewOutcome::Crashed(error.message().to_owned()))?,
    };
    let source = app.files.source();
    if worker.loads(&app.entry, &source) {
        return Ok((worker, false));
    }
    worker
        .load(&app.entry, source)
        .map_err(|error| ViewOutcome::Crashed(error.message().to_owned()))?;
    Ok((worker, true))
}

struct HeldQueries<'a> {
    shared: &'a Arc<Mutex<Inner>>,
    app: BlockId,
}

impl<'a> HeldQueries<'a> {
    fn of(app: &BlockId, inner: &mut Inner, shared: &'a Arc<Mutex<Inner>>) -> Self {
        inner.subscriptions.hold(app);
        Self {
            shared,
            app: app.clone(),
        }
    }
}

impl Drop for HeldQueries<'_> {
    fn drop(&mut self) {
        if let Ok(mut inner) = open_state(self.shared) {
            inner.subscriptions.release(&self.app);
        }
    }
}

struct ViewHost<'a, 'b> {
    shared: &'a Arc<Mutex<Inner>>,
    sender: &'a Sender<ViewMsg>,
    view: i64,
    state: &'b mut ViewState,
    queries: Option<HeldQueries<'a>>,
    #[cfg(test)]
    crash: Option<(usize, u32)>,
}

impl ViewHost<'_, '_> {
    fn watch(&mut self, slot: u64, query: String, args: Value) -> Result<Value, AppError> {
        let subscription = NEXT_WATCH.fetch_sub(1, Ordering::Relaxed);
        let sender = self.sender.clone();
        let view = self.view;
        let deliver: Results = Box::new(move |outcome| {
            sender
                .send(ViewMsg::Push {
                    view,
                    subscription,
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

    fn action(&mut self, action: &str, args: Value) -> Result<Value, AppError> {
        let mut inner =
            state_of(self.shared).map_err(|error| AppError::new(AppErrorKind::Worker, error))?;
        self.queries
            .get_or_insert_with(|| HeldQueries::of(&self.state.block, &mut inner, self.shared));
        let run = run_view_action(&mut inner, self.state, action, args);
        match &run {
            Ok(_) => self.state.done += 1,
            Err(error) => self.state.refused = Some(error.message().to_owned()),
        }
        #[cfg(test)]
        if let Some((_, pid)) = self.crash.filter(|(after, _)| *after == self.state.done) {
            kill(pid);
        }
        run
    }
}

#[cfg(test)]
fn kill(pid: u32) {
    let _ = unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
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
        match ViewRequest::parse(request)? {
            ViewRequest::Watch { slot, name, args } => self.watch(slot, name, args),
            ViewRequest::Action { name, args } => self.action(&name, args),
        }
    }
}
