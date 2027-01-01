use std::cell::OnceCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use liquid_app_runtime::{
    AppError, AppErrorKind, AppWorker, Host, ViewRequest, WALL_CLOCK_LIMIT_MS, until,
};
use liquid_core::{AppBlock, AppCall, AppRuntime, BlockId, PageId, ShownApp};
use serde_json::{Value, json};

use crate::life::Life;
use crate::message::message;
use crate::state::{Inner, STOPPED, State, locked, open_state, state_of};
use crate::subscriptions::{AppQuery, Delivery, Latest, Results, ViewOutcome};

const MOST_ENDS: usize = 3;
const LOST: &str = "the App worker stopped";
const ENDS_COUNT_FOR: Duration = Duration::from_secs(60);

const LAST_EVENTS: Duration = Duration::from_millis(WALL_CLOCK_LIMIT_MS);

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
        tick: Option<Arc<()>>,
        asked: Option<Arc<()>>,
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
    Exited,
    Retry,
    Shutdown,
    #[cfg(test)]
    Crash {
        after_actions: usize,
    },
}

pub(crate) struct ViewThread {
    pub(crate) sender: Sender<ViewMsg>,
    pub(crate) asked: Weak<()>,
    pub(crate) thread: JoinHandle<()>,
}

pub(crate) fn spawn(shared: Weak<Mutex<Inner>>, life: Life) -> std::io::Result<ViewThread> {
    let (sender, inbox) = mpsc::channel();
    let driver = Driver {
        shared,
        sender: sender.clone(),
        app: None,
        losses: 0,
        exits: Vec::new(),
        retries: false,
        worker: None,
        views: HashMap::new(),
        #[cfg(test)]
        crash_after: None,
    };
    let events = Arc::new(());
    let asked = Arc::downgrade(&events);
    let thread = std::thread::Builder::new()
        .name("liquid-app-views".into())
        .spawn(move || {
            let closing = OnceCell::new();
            let over = Rc::new(move || {
                life.over()
                    && (Arc::strong_count(&events) == 1
                        || closing.get_or_init(Instant::now).elapsed() >= LAST_EVENTS)
            });
            let ends = over.clone();
            until(move || ends(), || driver.run(inbox, &*over));
        })?;
    Ok(ViewThread {
        sender,
        asked,
        thread,
    })
}

fn lost(worker: &mut AppWorker) -> bool {
    worker.pid().is_some() && worker.lost_views()
}

struct Driver {
    shared: Weak<Mutex<Inner>>,
    sender: Sender<ViewMsg>,
    app: Option<AppBlock>,
    losses: usize,
    exits: Vec<Instant>,
    retries: bool,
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
    pressed: bool,
    done: usize,
    failed: Option<(AppError, ViewOutcome)>,
    stopped: Option<String>,
    waits: bool,
    opened: u64,
    since: Instant,
    ends: usize,
}

impl ViewState {
    fn over(&self) -> bool {
        self.ends >= MOST_ENDS
    }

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

const BY_PERSON: [&str; 13] = [
    "onClick",
    "onContextMenu",
    "onDoubleClick",
    "onEnter",
    "onEscape",
    "onFiles",
    "onInput",
    "onKeyDown",
    "onKeyUp",
    "onPaste",
    "onPointerDown",
    "onPointerUp",
    "onStep",
];

fn by_person(sent: &Value) -> bool {
    let then = sent["then"].as_array().into_iter().flatten();
    std::iter::once(sent)
        .chain(then)
        .filter_map(|step| step["on"].as_str())
        .any(|on| BY_PERSON.contains(&on))
}

enum Turn {
    Answered(Result<Value, ViewOutcome>),
    Ended(ViewOutcome),
    Reloaded,
}

impl Driver {
    fn run(mut self, inbox: Receiver<ViewMsg>, over: &dyn Fn() -> bool) {
        while let Ok(message) = inbox.recv() {
            let stop = matches!(message, ViewMsg::Shutdown);
            self.handle(message);
            if stop || over() {
                break;
            }
            if !self.retries && self.waiting().is_some() {
                self.retries = self.sender.send(ViewMsg::Retry).is_ok();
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
                self.losses = 0;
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
                        pressed: false,
                        done: 0,
                        failed: None,
                        stopped: None,
                        waits: true,
                        opened: 0,
                        since: Instant::now(),
                        ends: 0,
                    },
                );
            }
            ViewMsg::Event {
                tick,
                asked: _asked,
                view,
                handler,
                mut value,
            } => {
                let shown =
                    |shared: Arc<Mutex<Inner>>| locked(&shared).view_owner.contains_key(&view);
                if tick.is_some() && !self.shared.upgrade().is_some_and(shown) {
                    return;
                }
                let opened = value.as_object_mut().and_then(|held| held.remove("opened"));
                let heard = |state: &&mut ViewState| {
                    !state.waits && !state.over() && opened == Some(json!(state.opened))
                };
                let Some(state) = self.views.get_mut(&view).filter(heard) else {
                    return;
                };
                if value["ran"].as_u64() > Some(0) {
                    state.stopped = None;
                }
                state.pressed = tick.is_none() && by_person(&value["sent"]);
                let turn = self.session(view, None, false, |worker, host| {
                    worker.view_event(view as u64, handler, value, host)
                });
                if matches!(turn, Turn::Answered(_)) {
                    self.losses = 0;
                }
                self.follow(view, turn);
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
                        self.act(view, None, |worker, host| {
                            worker.view_push(view as u64, slot, value, host)
                        });
                    }
                    Err(error) => {
                        let text = error.clone();
                        self.act(view, Some(error), |worker, host| {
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
            ViewMsg::Exited => {
                self.exits.retain(|exit| exit.elapsed() < ENDS_COUNT_FOR);
                if self.exits.len() < MOST_ENDS && self.worker.as_mut().is_some_and(lost) {
                    self.exits.push(Instant::now());
                    self.refresh();
                }
            }
            ViewMsg::Retry => {
                self.retries = false;
                self.reopen();
            }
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
        refused: Option<String>,
        run: impl FnOnce(&mut AppWorker, &mut dyn Host) -> Result<Value, AppError>,
    ) {
        let turn = self.session(view, refused, false, run);
        self.follow(view, turn);
    }

    fn follow(&mut self, view: i64, turn: Turn) {
        match turn {
            Turn::Answered(outcome) => return self.emit(view, outcome),
            Turn::Ended(failure) => self.ended(view, failure),
            Turn::Reloaded if self.losses >= MOST_ENDS => {
                for view in self.views.keys().copied().collect::<Vec<_>>() {
                    self.stop(view, LOST);
                }
            }
            Turn::Reloaded => {}
        }
        self.reopen_all();
    }

    fn ended(&mut self, view: i64, failure: ViewOutcome) {
        let (Some(state), ViewOutcome::Crashed(told)) = (self.views.get_mut(&view), failure) else {
            return;
        };
        let counts = state.since.elapsed() <= ENDS_COUNT_FOR;
        state.ends = if counts { state.ends + 1 } else { 0 };
        if state.over() {
            return self.stop(view, &told);
        }
        state.stopped = Some(told);
    }

    fn stop(&mut self, view: i64, told: &str) {
        let Some(state) = self.views.get_mut(&view) else {
            return;
        };
        (state.ends, state.waits) = (MOST_ENDS, false);
        self.release_watches(view);
        let over = format!(
            "{told}. This view stopped {MOST_ENDS} times in a row and stays closed; open its Page again to try once more"
        );
        self.emit(view, Err(ViewOutcome::Crashed(over)));
    }

    fn refresh(&mut self) {
        let views: Vec<i64> = self.views.keys().copied().collect();
        for view in views {
            match self.session(view, None, false, |_, _| Ok(Value::Null)) {
                Turn::Answered(Ok(_)) => {}
                turn => {
                    self.release_watches(view);
                    self.follow(view, turn);
                }
            }
        }
    }

    fn reopen_all(&mut self) {
        let views: Vec<i64> = self.views.keys().copied().collect();
        for view in views {
            self.release_watches(view);
            if let Some(state) = self.views.get_mut(&view)
                && !state.over()
            {
                state.waits = true;
                state.opened += 1;
            }
        }
    }

    fn waiting(&self) -> Option<i64> {
        let waiting = self.views.iter().filter(|(_, state)| state.waits);
        let next = waiting.min_by_key(|(view, state)| (state.ends, **view));
        next.map(|(view, _)| *view)
    }

    fn reopen(&mut self) {
        let Some(view) = self.waiting() else {
            return;
        };
        let state = self.views.get_mut(&view).expect("a waiting view is open");
        state.waits = false;
        state.since = Instant::now();
        let stopped = (state.stopped.as_ref())
            .map(|told| format!("This App started again and lost what was not saved: {told}"));
        let turn = self.session(view, None, true, |worker, host| {
            worker.reopen_view(view as u64, stopped, host)
        });
        self.follow(view, turn);
    }

    fn session(
        &mut self,
        view: i64,
        refused: Option<String>,
        opens: bool,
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
        let turn = self.turn(&shared, view, &mut state, opens, run);
        state.pressed = false;
        self.views.insert(view, state);
        turn
    }

    fn turn(
        &mut self,
        shared: &Arc<Mutex<Inner>>,
        view: i64,
        state: &mut ViewState,
        opens: bool,
        run: impl FnOnce(&mut AppWorker, &mut dyn Host) -> Result<Value, AppError>,
    ) -> Turn {
        let (app, runtime) = match checked_app(shared, state) {
            Err(failure) => return Turn::Answered(Err(failure)),
            Ok(checked) => checked,
        };
        let changed = self
            .app
            .as_ref()
            .is_none_or(|running| running.entry != app.entry || running.files != app.files);
        if changed {
            self.losses = 0;
            let others = self.views.values_mut();
            others.chain([&mut *state]).for_each(|state| state.ends = 0);
        }
        if state.over() {
            return Turn::Answered(Ok(Value::Null));
        }
        if !changed && self.worker.as_mut().is_some_and(lost) {
            for view in self.views.values_mut().chain([&mut *state]) {
                view.stopped.get_or_insert_with(|| LOST.to_owned());
            }
            self.losses += 1;
            if self.losses >= MOST_ENDS {
                return Turn::Reloaded;
            }
        }
        let app = self.app.insert(app);
        let (worker, loaded) = match worker_for(app, changed, runtime, &mut self.worker) {
            Ok((worker, true)) => {
                let sender = self.sender.clone();
                worker.on_exit(move || {
                    let _ = sender.send(ViewMsg::Exited);
                });
                if !opens {
                    return Turn::Reloaded;
                }
                (worker, true)
            }
            Ok(ready) => ready,
            Err(error) => {
                let failure = ViewOutcome::Crashed(error.message().to_owned());
                let held = self.worker.as_ref();
                return match held.is_some_and(|held| held.pid().is_none()) {
                    true => Turn::Ended(failure),
                    false => Turn::Answered(Err(failure)),
                };
            }
        };
        let mut host = ViewHost {
            app,
            shared,
            sender: &self.sender,
            view,
            state,
            queries: None,
            #[cfg(test)]
            crash: self.crash_after.zip(worker.pid()),
        };
        let outcome = run(worker, &mut host);
        drop(host);
        let (gone, lost) = (worker.pid().is_none(), worker.lost_views());
        if loaded {
            self.reopen_all();
        }
        match outcome {
            Err(error) if gone => Turn::Ended(state.failure(error)),
            Err(_) if lost => Turn::Reloaded,
            outcome => Turn::Answered(outcome.map_err(|error| state.failure(error))),
        }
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
        let outcome = match outcome.map(|answer| marked(answer, state.opened)) {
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

fn marked(mut answer: Value, opened: u64) -> Value {
    for at in ["/css", "/tree/css"] {
        if let Some(Value::Object(css)) = answer.pointer_mut(at) {
            css.insert("opened".into(), json!(opened));
        }
    }
    answer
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

fn worker_for<'a>(
    app: &AppBlock,
    changed: bool,
    runtime: AppRuntime,
    held: &'a mut Option<AppWorker>,
) -> Result<(&'a mut AppWorker, bool), AppError> {
    let worker = match held {
        Some(worker) => worker,
        None => held.insert(AppWorker::spawn(&runtime.program, runtime.confinement)?),
    };
    let loads = changed || !worker.alive();
    if loads {
        worker.load(&app.entry, app.files.source())?;
    }
    Ok((worker, loads))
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
    app: &'b AppBlock,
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

    fn action(&mut self, action: &str, args: Value, pressed: bool) -> Result<Value, AppError> {
        let mut inner =
            state_of(self.shared).map_err(|error| AppError::new(AppErrorKind::Worker, error))?;
        self.queries
            .get_or_insert_with(|| HeldQueries::of(&self.state.block, &mut inner, self.shared));
        let shown = ShownApp {
            app: self.app,
            pressed: pressed && self.state.pressed,
        };
        let run = run_view_action(&mut inner, self.state, shown, action, args);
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
    unsafe {
        libc::kill(pid as libc::pid_t, libc::SIGKILL);
        let mut ended = std::mem::zeroed();
        libc::waitid(libc::P_PID, pid, &mut ended, libc::WEXITED | libc::WNOWAIT);
    }
}

fn run_view_action(
    inner: &mut State<'_>,
    state: &ViewState,
    shown: ShownApp<'_>,
    action: &str,
    args: Value,
) -> Result<Value, AppError> {
    let run = inner.workspace.run_action_from(
        &state.page,
        &state.block,
        &state.call,
        action,
        args,
        Some(shown),
    );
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
            ViewRequest::Action {
                name,
                args,
                pressed,
            } => self.action(&name, args, pressed),
        }
    }
}
