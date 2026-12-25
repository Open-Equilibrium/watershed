use std::{
    fs::File,
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use confined_worker::Confinement;
use liquid_core::{Answer, Ask, LocalModel, ModelFailure, ModelInfo, ModelState, Progress};

use crate::download::{Loaded, Told, download};
use crate::file::{Checked, Source, Store};
use crate::host::{Helper, HelperFailure};
use crate::memory::{Memory, Pressure};

const REST: Duration = Duration::from_secs(120);
const LOOK_EVERY: Duration = Duration::from_secs(5);

type Watcher = Box<dyn Fn() + Send + Sync>;

pub struct Setup {
    pub folder: PathBuf,
    pub source: Source,
    pub info: ModelInfo,
    pub least_memory: u64,
    pub program: PathBuf,
    pub confinement: Confinement,
    pub memory: Box<dyn Memory>,
    pub only_https: bool,
    pub rest: Duration,
    pub look_every: Duration,
}

impl Setup {
    pub const REST: Duration = REST;
    pub const LOOK_EVERY: Duration = LOOK_EVERY;
}

struct Running {
    helper: Arc<Helper>,
    used: Instant,
    _lock: File,
}

#[derive(Default)]
struct Pace {
    rows: u32,
    spent: Duration,
}

struct Shared {
    setup: Setup,
    store: Store,
    state: Mutex<ModelState>,
    watchers: Mutex<Vec<Watcher>>,
    running: Mutex<Option<Running>>,
    deciding: Mutex<()>,
    canceled: AtomicBool,
    ended: AtomicBool,
    short: AtomicBool,
    fetching: Mutex<()>,
    closed: AtomicBool,
    pace: Mutex<Pace>,
}

pub struct LlamaModel(Arc<Shared>);

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    fn become_state(&self, state: ModelState) {
        if self.closed.load(Ordering::SeqCst) {
            return;
        }
        let before = std::mem::replace(&mut *locked(&self.state), state);
        if before != state {
            for changed in locked(&self.watchers).iter() {
                changed();
            }
        }
    }

    fn progress(&self, seconds_left: Option<u64>) -> Progress {
        Progress {
            loaded: self.store.loaded(),
            total: self.store.source().bytes,
            seconds_left,
        }
    }

    fn found(&self) -> ModelState {
        let (needs, has) = (self.setup.least_memory, self.setup.memory.whole());
        if has < needs {
            return ModelState::TooLittleMemory { needs, has };
        }
        match self.store.held() {
            Checked::Good(()) => ModelState::Ready,
            Checked::Missing if self.store.loaded() > 0 => {
                ModelState::Interrupted(self.progress(None))
            }
            Checked::Wrong => self.wrong_file(),
            _ => ModelState::Missing,
        }
    }

    fn wrong_file(&self) -> ModelState {
        self.store.drop_whole();
        ModelState::WrongFile
    }

    fn is_offered(&self) -> bool {
        !matches!(
            *locked(&self.state),
            ModelState::TooLittleMemory { .. }
                | ModelState::NoGraphics
                | ModelState::Ready
                | ModelState::WaitsForMemory
        )
    }

    fn fetch(&self) -> ModelState {
        let Ok(Some(_lock)) = self.store.lock() else {
            return ModelState::Interrupted(self.progress(None));
        };
        if self.store.held() == Checked::Good(()) {
            return ModelState::Ready;
        }
        match self.store.lacks_space() {
            Ok(Some((needs, free))) => return ModelState::NoSpace { needs, free },
            Ok(None) => {}
            Err(_) => return ModelState::Interrupted(self.progress(None)),
        }
        let ended = || self.ended.load(Ordering::Relaxed);
        let tell = |told: Told| {
            self.become_state(ModelState::Loading(Progress {
                loaded: told.loaded,
                total: self.store.source().bytes,
                seconds_left: told.seconds_left,
            }));
        };
        match download(&self.store, self.setup.only_https, &ended, &tell) {
            Loaded::Whole => {}
            Loaded::Ended => return ModelState::Paused(self.progress(None)),
            Loaded::Interrupted => return ModelState::Interrupted(self.progress(None)),
        }
        self.become_state(ModelState::Checking);
        match self.store.finish(&ended) {
            Ok(Checked::Good(())) => ModelState::Ready,
            Ok(Checked::Wrong) => ModelState::WrongFile,
            Ok(Checked::Ended) => ModelState::Paused(self.progress(None)),
            _ => ModelState::Interrupted(self.progress(None)),
        }
    }

    fn end_helper(&self) {
        let running = locked(&self.running).take();
        if let Some(running) = running {
            running.helper.stop();
        }
    }

    fn is_canceled(&self) -> bool {
        self.canceled.load(Ordering::SeqCst)
    }

    fn wait_for_memory(self: &Arc<Self>) -> ModelFailure {
        self.become_state(ModelState::WaitsForMemory);
        let shared = Arc::downgrade(self);
        let look_every = self.setup.look_every;
        thread::spawn(move || {
            loop {
                thread::sleep(look_every);
                let Some(shared) = shared.upgrade() else {
                    return;
                };
                if *locked(&shared.state) != ModelState::WaitsForMemory {
                    return;
                }
                let free = shared.setup.memory.pressure() == Pressure::None;
                if free && matches!(shared.store.lock(), Ok(Some(_))) {
                    return shared.become_state(shared.found());
                }
            }
        });
        ModelFailure::Missing
    }

    fn watch_helper(self: &Arc<Self>, helper: &Arc<Helper>) {
        let (shared, watched) = (Arc::downgrade(self), Arc::downgrade(helper));
        let look_every = self.setup.look_every;
        thread::spawn(move || {
            loop {
                thread::sleep(look_every);
                let (Some(shared), Some(watched)) = (shared.upgrade(), watched.upgrade()) else {
                    return;
                };
                let mut running = locked(&shared.running);
                let Some(now) = running.as_ref() else {
                    return;
                };
                if !Arc::ptr_eq(&now.helper, &watched) {
                    return;
                }
                let critical = shared.setup.memory.pressure() == Pressure::Critical;
                let rested = now.used.elapsed() >= shared.setup.rest;
                let resting = rested.then(|| shared.deciding.try_lock().ok()).flatten();
                if critical || resting.is_some() {
                    shared.short.store(critical, Ordering::SeqCst);
                    let ended = running.take();
                    drop(running);
                    if let Some(ended) = ended {
                        ended.helper.stop();
                    }
                    return;
                }
            }
        });
    }

    fn helper(self: &Arc<Self>) -> Result<Arc<Helper>, ModelFailure> {
        if let Some(running) = locked(&self.running).as_mut()
            && running.helper.running()
        {
            running.used = Instant::now();
            return Ok(running.helper.clone());
        }
        self.end_helper();
        if self.setup.memory.pressure() != Pressure::None {
            return Err(self.wait_for_memory());
        }
        let stopped = |error: std::io::Error| ModelFailure::Stopped(error.to_string());
        let Some(lock) = self.store.lock().map_err(stopped)? else {
            return Err(self.wait_for_memory());
        };
        let file = match self.store.open(&|| self.is_canceled()).map_err(stopped)? {
            Checked::Good(file) => file,
            Checked::Ended => return Err(ModelFailure::Canceled),
            Checked::Missing => {
                self.become_state(self.found());
                return Err(ModelFailure::Missing);
            }
            Checked::Wrong => {
                self.become_state(self.wrong_file());
                return Err(ModelFailure::Missing);
            }
        };
        let helper = Helper::start(&self.setup.program, self.setup.confinement, file);
        let helper = Arc::new(helper.map_err(|failure| self.failed(failure))?);
        *locked(&self.running) = Some(Running {
            helper: helper.clone(),
            used: Instant::now(),
            _lock: lock,
        });
        self.watch_helper(&helper);
        Ok(helper)
    }

    fn opened(self: &Arc<Self>) -> Result<Arc<Helper>, ModelFailure> {
        self.canceled.store(false, Ordering::SeqCst);
        self.short.store(false, Ordering::SeqCst);
        let helper = self.helper()?;
        if self.is_canceled() {
            self.end_helper();
            return Err(ModelFailure::Canceled);
        }
        helper.ready().map_err(|failure| self.failed(failure))?;
        Ok(helper)
    }

    fn try_a_word(self: &Arc<Self>) {
        let _one = locked(&self.deciding);
        match self.opened() {
            Err(ModelFailure::Missing) => {}
            Err(ModelFailure::Stopped(_)) => self.become_state(ModelState::NoGraphics),
            Ok(_) | Err(ModelFailure::Canceled) => self.become_state(ModelState::Ready),
        }
    }

    fn failed(self: &Arc<Self>, failure: HelperFailure) -> ModelFailure {
        self.end_helper();
        match failure {
            _ if self.is_canceled() => ModelFailure::Canceled,
            HelperFailure::NoGraphics if self.setup.memory.pressure() != Pressure::None => {
                self.wait_for_memory()
            }
            HelperFailure::NoGraphics => {
                self.become_state(ModelState::NoGraphics);
                ModelFailure::Missing
            }
            _ if self.short.load(Ordering::SeqCst) => self.wait_for_memory(),
            HelperFailure::Stopped(reason) => ModelFailure::Stopped(reason),
        }
    }
}

impl LlamaModel {
    pub fn new(setup: Setup) -> Self {
        let store = Store::new(setup.folder.clone(), setup.source.clone());
        let shared = Arc::new(Shared {
            setup,
            store,
            state: Mutex::new(ModelState::Missing),
            watchers: Mutex::default(),
            running: Mutex::default(),
            deciding: Mutex::default(),
            canceled: AtomicBool::new(false),
            ended: AtomicBool::new(false),
            short: AtomicBool::new(false),
            fetching: Mutex::default(),
            closed: AtomicBool::new(false),
            pace: Mutex::default(),
        });
        *locked(&shared.state) = shared.found();
        Self(shared)
    }

    pub fn helper_id(&self) -> Option<u32> {
        let running = locked(&self.0.running);
        running.as_ref().map(|running| running.helper.id())
    }
}

impl Drop for LlamaModel {
    fn drop(&mut self) {
        self.0.closed.store(true, Ordering::SeqCst);
        self.0.ended.store(true, Ordering::SeqCst);
        self.cancel();
        self.0.end_helper();
    }
}

impl LocalModel for LlamaModel {
    fn info(&self) -> ModelInfo {
        let pace = locked(&self.0.pace);
        let per_row = pace.spent.checked_div(pace.rows);
        ModelInfo {
            millis_per_row: per_row.map(|spent| spent.as_millis() as u64),
            ..self.0.setup.info.clone()
        }
    }

    fn state(&self) -> ModelState {
        *locked(&self.0.state)
    }

    fn load(&self) {
        let shared = self.0.clone();
        thread::spawn(move || {
            let Ok(_fetching) = shared.fetching.try_lock() else {
                return;
            };
            if shared.is_offered() {
                shared.ended.store(false, Ordering::SeqCst);
                shared.become_state(ModelState::Loading(shared.progress(None)));
                match shared.fetch() {
                    ModelState::Ready => shared.try_a_word(),
                    state => shared.become_state(state),
                }
            }
        });
    }

    fn pause(&self) {
        self.0.ended.store(true, Ordering::SeqCst);
    }

    fn remove(&self) {
        self.cancel();
        self.pause();
        let shared = self.0.clone();
        thread::spawn(move || {
            let _fetching = locked(&shared.fetching);
            shared.become_state(ModelState::Removing);
            let _last = locked(&shared.deciding);
            shared.end_helper();
            if let Ok(Some(_lock)) = shared.store.lock() {
                let _ = shared.store.remove();
            }
            shared.become_state(shared.found());
        });
    }

    fn watch(&self, changed: Watcher) {
        locked(&self.0.watchers).push(changed);
    }

    fn decide(&self, ask: &Ask) -> Result<Vec<Answer>, ModelFailure> {
        let shared = &self.0;
        let _one = locked(&shared.deciding);
        let helper = shared.opened()?;
        let began = Instant::now();
        let answers = helper
            .decide(ask)
            .map_err(|failure| shared.failed(failure))?;
        let mut pace = locked(&shared.pace);
        pace.rows += 1;
        pace.spent += began.elapsed();
        drop(pace);
        if let Some(running) = locked(&shared.running).as_mut() {
            running.used = Instant::now();
        }
        Ok(answers)
    }

    fn cancel(&self) {
        self.0.canceled.store(true, Ordering::SeqCst);
        if self.0.deciding.try_lock().is_err() {
            self.0.end_helper();
        }
    }
}
