use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use liquid_core::{
    Actor, AppCall, Applied, BlockId, Changed, Error, Mutation, Origin, Permission, Ran, Request,
    Workspace,
};

use crate::api::replica::LiquidWorkspace;
use crate::api::workspace::BridgeMutation;
use crate::app_view::{ViewMsg, ViewThread};
use crate::given::given;
use crate::message::message;
use crate::opening::SessionLock;
use crate::replica_store::Replica;
use crate::subscriptions::Subscriptions;
use crate::tidy::Waker;

pub(crate) const STOPPED: &str =
    "the Workspace stopped after an internal error; quit and reopen Liquid";

const RETRY: Duration = Duration::from_secs(1);

pub(crate) const READ_ONLY: &str = "a version is read-only";

pub(crate) struct Inner {
    pub(crate) workspace: Workspace<Replica>,
    pub(crate) subscriptions: Subscriptions,
    pub(crate) runner: bool,
    pub(crate) views: HashMap<BlockId, ViewThread>,
    pub(crate) threads: Vec<JoinHandle<()>>,
    pub(crate) view_owner: HashMap<i64, BlockId>,
    pub(crate) tidy: Option<Waker>,
    pub(crate) typing: Option<Waker>,
    typing_tried: Option<Instant>,
    typing_told: bool,
    pub(crate) unsaved: Option<String>,
    _lock: Option<SessionLock>,
}

impl Inner {
    pub(crate) fn new(workspace: Workspace<Replica>, lock: Option<SessionLock>) -> Self {
        let unsaved = workspace.typing_held().cloned().map(message);
        Self {
            typing_tried: None,
            typing_told: unsaved.is_some(),
            unsaved,
            workspace,
            subscriptions: Subscriptions::default(),
            runner: false,
            views: HashMap::new(),
            threads: Vec::new(),
            view_owner: HashMap::new(),
            tidy: None,
            typing: None,
            _lock: lock,
        }
    }

    pub(crate) fn owner(&self) -> Actor {
        Actor::Person(self.workspace.owner().clone())
    }

    pub(crate) fn finish_typing(&mut self) -> Result<(), Error> {
        let finished = self.workspace.finish_typing();
        self.typing_tried = finished.is_err().then(Instant::now);
        match finished {
            Ok(changed) => {
                (self.typing_told, self.unsaved) = (false, None);
                self.tell(&changed);
                Ok(())
            }
            Err(error) => {
                self.tell_held();
                Err(error)
            }
        }
    }

    fn tell_held(&mut self) {
        if let Some(why) = self.workspace.typing_held().cloned()
            && !std::mem::replace(&mut self.typing_told, true)
        {
            self.unsaved = Some(message(why));
            self.notify(&[Changed::Workspace]);
        }
    }

    pub(crate) fn try_finish_typing(&mut self) {
        if self.typing_tried.is_none_or(|at| at.elapsed() >= RETRY) {
            self.finish_typing().ok();
        }
    }

    fn tell(&mut self, changed: &[Changed]) {
        if !changed.is_empty() {
            self.notify(changed);
        }
    }

    pub(crate) fn owner_call(&self) -> AppCall {
        AppCall {
            actor: self.owner(),
            permission: Permission::Owner,
            origin: Origin::Ui,
        }
    }

    pub(crate) fn settle<T: Settles>(&mut self, outcome: Result<T, Error>) -> Result<T, Error> {
        let ended = self.workspace.take_ended();
        self.tell(&ended);
        match &outcome {
            Ok(done) => self.notify(&done.changes()),
            Err(error) if self.workspace.typing_held() == Some(error) => self.unsaved = None,
            Err(_) => {}
        }
        self.release_unfollowed();
        outcome
    }
}

pub(crate) trait Settles {
    fn changes(&self) -> Vec<Changed>;
}

impl Settles for Ran {
    fn changes(&self) -> Vec<Changed> {
        self.changed.clone()
    }
}

impl Settles for Option<Ran> {
    fn changes(&self) -> Vec<Changed> {
        self.as_ref().map(Settles::changes).unwrap_or_default()
    }
}

impl Settles for Vec<Ran> {
    fn changes(&self) -> Vec<Changed> {
        self.iter().flat_map(Settles::changes).collect()
    }
}

impl Settles for Applied {
    fn changes(&self) -> Vec<Changed> {
        let mut changed = self.changed.clone();
        changed.extend(self.ran.changes());
        changed
    }
}

pub(crate) fn locked<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn state_of(shared: &Arc<Mutex<Inner>>) -> Result<State<'_>, String> {
    let mut state = open_state(shared)?;
    state.try_finish_typing();
    Ok(state)
}

pub(crate) fn open_state(shared: &Arc<Mutex<Inner>>) -> Result<State<'_>, String> {
    let guard = shared.lock().map_err(|_| STOPPED.to_string())?;
    Ok(State {
        guard: Some(guard),
        shared,
    })
}

pub(crate) struct State<'a> {
    guard: Option<MutexGuard<'a, Inner>>,
    shared: &'a Arc<Mutex<Inner>>,
}

impl Deref for State<'_> {
    type Target = Inner;

    fn deref(&self) -> &Inner {
        self.guard.as_deref().expect("the guard is held until drop")
    }
}

impl DerefMut for State<'_> {
    fn deref_mut(&mut self) -> &mut Inner {
        self.guard
            .as_deref_mut()
            .expect("the guard is held until drop")
    }
}

impl Drop for State<'_> {
    fn drop(&mut self) {
        let Some(mut guard) = self.guard.take() else {
            return;
        };
        let claimed = guard.claim_runner();
        drop(guard);
        if claimed {
            crate::app_query::start(self.shared);
        }
    }
}

impl LiquidWorkspace {
    pub(crate) fn state(&self) -> Result<State<'_>, String> {
        state_of(&self.inner)
    }

    pub(crate) fn writable(&self) -> Result<State<'_>, Error> {
        if self.read_only {
            return Err(Error::Refused(READ_ONLY.into()));
        }
        let mut state = open_state(&self.inner).map_err(Error::Storage)?;
        state.finish_typing().ok();
        Ok(state)
    }

    pub(crate) fn ask<T>(
        &self,
        read: impl FnOnce(&mut Workspace<Replica>) -> Result<T, Error>,
    ) -> Result<T, String> {
        read(&mut self.state()?.workspace).map_err(message)
    }

    pub(crate) fn change(
        &self,
        change: impl FnOnce(&mut Workspace<Replica>, &Actor) -> Result<Applied, Error>,
    ) -> Result<Applied, Error> {
        let mut inner = self.writable()?;
        let owner = inner.owner();
        let outcome = change(&mut inner.workspace, &owner);
        inner.settle(outcome)
    }

    pub(crate) fn change_start<T>(
        &self,
        change: impl FnOnce(&mut Workspace<Replica>) -> Result<T, Error>,
    ) -> Result<T, String> {
        let mut inner = self.writable().map_err(message)?;
        let changed = change(&mut inner.workspace).map_err(message)?;
        inner.notify(&[Changed::Starts]);
        Ok(changed)
    }

    pub(crate) fn change_maybe(
        &self,
        change: impl FnOnce(&mut Workspace<Replica>, &Actor) -> Result<Option<Applied>, Error>,
    ) -> Result<bool, String> {
        match self.change(|workspace, actor| change(workspace, actor)?.ok_or(Error::NoChange)) {
            Ok(_) => Ok(true),
            Err(Error::NoChange) => Ok(false),
            Err(error) => Err(message(error)),
        }
    }

    pub(crate) fn done(&self, mutation: Mutation) -> Result<Applied, String> {
        self.mutate(mutation).map_err(message)
    }

    pub(crate) fn link_row(&self, asked: &BridgeMutation) -> Result<Applied, String> {
        let cell = (
            given(&asked.block, "block")?,
            given(&asked.row, "row")?,
            given(&asked.field, "field")?,
        );
        let link = given(&asked.link, "link")?;
        self.change(|workspace, owner| {
            workspace.link_row(owner.clone(), Origin::Ui, cell, &link, asked.on)
        })
        .map_err(message)
    }

    pub(crate) fn ensure(&self, mutation: Mutation) -> Result<(), String> {
        match self.mutate(mutation) {
            Ok(_) | Err(Error::NoChange) => Ok(()),
            Err(error) => Err(message(error)),
        }
    }

    pub(crate) fn mutate(&self, mutation: Mutation) -> Result<Applied, Error> {
        if self.read_only {
            return Err(Error::Refused(READ_ONLY.into()));
        }
        let mut inner = open_state(&self.inner).map_err(Error::Storage)?;
        let resting = inner.workspace.typing_rests_in().is_none();
        let request = Request {
            actor: inner.owner(),
            origin: Origin::Ui,
            mutation,
        };
        let applied = inner.workspace.type_into(request);
        inner.tell_held();
        match &inner.typing {
            Some(waker) if resting && inner.workspace.typing_rests_in().is_some() => {
                let _ = waker.send(());
            }
            Some(_) => {}
            None => drop(inner.finish_typing()),
        }
        inner.settle(applied)
    }

    pub(crate) fn apply_as(
        &self,
        actor: Actor,
        origin: Origin,
        mutation: Mutation,
    ) -> Result<Applied, String> {
        self.change(|workspace, _| {
            workspace.apply(Request {
                actor,
                origin,
                mutation,
            })
        })
        .map_err(message)
    }
}

impl Drop for LiquidWorkspace {
    fn drop(&mut self) {
        if !self.owns_threads {
            return;
        }
        self.channel = None;
        let views = {
            let mut inner = locked(&self.inner);
            inner.tidy = None;
            inner.typing = None;
            inner.take_views()
        };
        for view in &views {
            let _ = view.sender.send(ViewMsg::Shutdown);
        }
        for view in views {
            let _ = view.thread.join();
        }
        loop {
            let threads = std::mem::take(&mut locked(&self.inner).threads);
            if threads.is_empty() {
                break;
            }
            for thread in threads {
                let _ = thread.join();
            }
        }
        let mut inner = locked(&self.inner);
        let _ = inner.finish_typing();
        drop(inner.workspace.replace_store(Replica::Closed));
    }
}
