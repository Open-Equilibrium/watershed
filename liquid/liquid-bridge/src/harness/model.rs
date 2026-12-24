use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use liquid_core::{Answer, Ask, LocalModel, ModelFailure, ModelInfo, ModelState, Progress};

use crate::state::locked;

type Watcher = Box<dyn Fn() + Send + Sync>;

const BYTES: u64 = 3_000_000_000;
const LOADED: u64 = 1_200_000_000;
const PATIENCE: Duration = Duration::from_secs(20);

#[derive(Default)]
struct Hold {
    holds: bool,
    deciding: bool,
    canceled: bool,
}

pub(crate) struct FakeModel {
    state: Mutex<ModelState>,
    pub(crate) update: Mutex<Option<u64>>,
    pub(crate) failure: Mutex<Option<ModelFailure>>,
    pub(crate) next: Mutex<VecDeque<Option<ModelFailure>>>,
    watchers: Mutex<Vec<Watcher>>,
    pub(crate) sure: Mutex<u8>,
    hold: Mutex<Hold>,
    held: Condvar,
    #[cfg(test)]
    pub(crate) asked: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl FakeModel {
    pub(crate) fn new(state: ModelState) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(state),
            update: Mutex::default(),
            failure: Mutex::default(),
            next: Mutex::default(),
            watchers: Mutex::default(),
            sure: Mutex::new(90),
            hold: Mutex::default(),
            held: Condvar::new(),
            #[cfg(test)]
            asked: Mutex::default(),
        })
    }

    fn wait(&self, hold: MutexGuard<'_, Hold>, until: impl Fn(&Hold) -> bool) -> bool {
        let waited = (self.held).wait_timeout_while(hold, PATIENCE, |hold| !until(hold));
        waited.is_ok_and(|(_, waited)| !waited.timed_out())
    }

    #[cfg(test)]
    pub(crate) fn hold(&self, holds: bool) {
        locked(&self.hold).holds = holds;
    }

    #[cfg(test)]
    pub(crate) fn is_deciding(&self) -> bool {
        self.wait(locked(&self.hold), |hold| hold.deciding)
    }

    #[cfg(test)]
    pub(crate) fn rests(&self) -> bool {
        !locked(&self.hold).deciding
    }

    #[cfg(test)]
    pub(crate) fn was_canceled(&self) -> bool {
        locked(&self.hold).canceled
    }

    pub(crate) fn become_state(&self, state: ModelState) {
        *locked(&self.state) = state;
        for changed in locked(&self.watchers).iter() {
            changed();
        }
    }

    fn progress(seconds_left: Option<u64>) -> Progress {
        Progress {
            loaded: LOADED,
            total: BYTES,
            seconds_left,
        }
    }
}

impl LocalModel for FakeModel {
    fn info(&self) -> ModelInfo {
        ModelInfo {
            name: "Fake 1".into(),
            maker: "Nobody".into(),
            license: "MIT".into(),
            license_url: "https://example.com/license".into(),
            source: "example.com".into(),
            bytes: BYTES,
            memory: 4 << 30,
            update: *locked(&self.update),
            millis_per_row: Some(1_000),
        }
    }

    fn state(&self) -> ModelState {
        *locked(&self.state)
    }

    fn load(&self) {
        self.become_state(ModelState::Loading(Self::progress(Some(240))));
    }

    fn pause(&self) {
        self.become_state(ModelState::Paused(Self::progress(None)));
    }

    fn remove(&self) {
        self.become_state(ModelState::Missing);
    }

    fn watch(&self, changed: Watcher) {
        locked(&self.watchers).push(changed);
    }

    fn decide(&self, ask: &Ask) -> Result<Vec<Answer>, ModelFailure> {
        #[cfg(test)]
        if let Some(asked) = locked(&self.asked).take() {
            asked();
        }
        let next = locked(&self.next).pop_front();
        if let Some(failure) = next.unwrap_or_else(|| locked(&self.failure).clone()) {
            return Err(failure);
        }
        let mut hold = locked(&self.hold);
        if hold.holds {
            (hold.deciding, hold.canceled) = (true, false);
            self.held.notify_all();
            let canceled = self.wait(hold, |hold| hold.canceled);
            locked(&self.hold).deciding = false;
            return Err(match canceled {
                true => ModelFailure::Canceled,
                false => ModelFailure::Stopped("nobody canceled".into()),
            });
        }
        drop(hold);
        let sure = *locked(&self.sure);
        let first = ask.row.iter().any(|(_, text)| text.contains("urgent"));
        let answers = ask.questions.iter().map(|question| {
            let mut percents = vec![0; question.options.len()];
            let (chosen, other) = if first { (0, 1) } else { (1, 0) };
            percents[chosen] = sure;
            percents[other] = 100 - sure;
            Answer {
                percents,
                unsure: None,
            }
        });
        Ok(answers.collect())
    }

    fn cancel(&self) {
        locked(&self.hold).canceled = true;
        self.held.notify_all();
    }
}
