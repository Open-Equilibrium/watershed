use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread::JoinHandle;

use liquid_core::{
    Actor, AppCall, Applied, BlockId, Changed, Error, FieldId, Lister, Mutation, Origin, PageId,
    Permission, Ran, Request, RowId, RowsDone, Workspace,
};

use crate::api::database::{BridgeCell, BridgeCellKind};
use crate::api::media::BridgeMedia;
use crate::api::replica::LiquidWorkspace;
use crate::api::workspace::{BridgeApplied, BridgeMutation, BridgeResource};
use crate::app_view::{ViewMsg, ViewThread};
use crate::given::{each, given};
use crate::life::Life;
use crate::linked::Answering;
use crate::message::message;
use crate::mirror::Mirror;
use crate::opening::SessionLock;
use crate::replica_store::Replica;
use crate::subscriptions::Subscriptions;
use crate::threads::{self, Listing};
use crate::tidy::Waker;

pub(crate) const STOPPED: &str =
    "the Workspace stopped after an internal error; quit and reopen Liquid";

const FILES_ALONE: &str =
    "files are added, or one is removed, in one field and without other changes";

pub(crate) const BLOCK_CHANGED: &str = "the Block changed while writing";

pub(crate) const READ_ONLY: &str = "a version is read-only";

fn cell_of(asked: &BridgeMutation) -> Result<(BlockId, RowId, FieldId), Error> {
    let cell = || {
        Ok((
            given(&asked.block, "block")?,
            given(&asked.row, "row")?,
            given(&asked.field, "field")?,
        ))
    };
    cell().map_err(Error::Refused)
}

pub(crate) struct Charted {
    pub(crate) page: PageId,
    pub(crate) tables: Vec<BlockId>,
}

pub(crate) const LINKS: [Changed; 2] = [Changed::Workspace, Changed::Automations];

pub(crate) struct Inner {
    pub(crate) changing: Weak<liquid_core::ImportProgress>,
    pub(crate) workspace: Workspace<Replica>,
    pub(crate) subscriptions: Subscriptions,
    pub(crate) runners: usize,
    pub(crate) views: HashMap<BlockId, ViewThread>,
    pub(crate) threads: Vec<JoinHandle<()>>,
    pub(crate) view_owner: HashMap<i64, BlockId>,
    pub(crate) ticks: HashMap<(i64, Option<u64>, u64), Weak<()>>,
    pub(crate) answering: HashMap<String, Arc<Answering>>,
    pub(crate) charted: HashMap<BlockId, Charted>,
    pub(crate) tidy: Option<Waker>,
    pub(crate) typing: Option<Waker>,
    pub(crate) closing: bool,
    pub(crate) life: Life,
    pub(crate) session: Option<(SessionLock, String)>,
}

impl Inner {
    pub(crate) fn new(
        workspace: Workspace<Replica>,
        session: Option<(SessionLock, String)>,
    ) -> Self {
        Self {
            workspace,
            changing: Weak::new(),
            subscriptions: Subscriptions::default(),
            runners: 0,
            views: HashMap::new(),
            threads: Vec::new(),
            view_owner: HashMap::new(),
            ticks: HashMap::new(),
            answering: HashMap::new(),
            charted: HashMap::new(),
            tidy: None,
            typing: None,
            closing: false,
            life: Life::new(),
            session,
        }
    }

    pub(crate) fn owner(&self) -> Actor {
        Actor::Person(self.workspace.owner().clone())
    }

    pub(crate) fn finish_typing(&mut self) -> Result<(), Error> {
        let finished = self.workspace.finish_typing();
        self.announce_typing();
        finished
    }

    pub(crate) fn try_finish_typing(&mut self) {
        if self.workspace.typing_may_end() {
            let _ = self.finish_typing();
        }
    }

    fn announce_typing(&mut self) {
        let ended = self.workspace.take_ended();
        if !ended.is_empty() {
            self.notify(&ended);
        }
    }

    pub(crate) fn owner_call(&self) -> AppCall {
        AppCall {
            actor: self.owner(),
            permission: Permission::Owner,
            origin: Origin::Ui,
        }
    }

    pub(crate) fn know_this_computer(&mut self) -> Result<(), Error> {
        threads::host().map_or(Ok(()), |host| self.this_computer_is(&host))
    }

    pub(crate) fn this_computer_is(&mut self, host: &str) -> Result<(), Error> {
        if self.workspace.local_host(host)? {
            self.notify(&LINKS);
            self.answer_held()?;
        }
        Ok(())
    }

    pub(crate) fn answer_held(&mut self) -> Result<(), Error> {
        let held = self.workspace.held_links()?;
        self.answering.retain(|link, answering| {
            let holds = held.iter().any(|held| held.link == *link);
            if !holds {
                answering.end();
            }
            holds
        });
        Ok(())
    }

    pub(crate) fn end_unlisted_here(&mut self) -> Result<(), Error> {
        if let Some(listing) = threads::listing() {
            self.end_unlisted(&listing, Lister::Here(&listing.host))?;
        }
        Ok(())
    }

    pub(crate) fn end_unlisted(
        &mut self,
        listing: &Listing,
        lister: Lister<'_>,
    ) -> Result<(), Error> {
        let ended = self
            .workspace
            .end_ended_agent_grants(listing.at, lister, &listing.live);
        if !matches!(&ended, Ok(done) if done.is_empty()) {
            self.notify(&[Changed::Workspace]);
        }
        ended.map(drop)
    }

    pub(crate) fn said<T>(&mut self, outcome: Result<T, Error>) -> Result<T, Error> {
        if self.workspace.typing_held() == outcome.as_ref().err() {
            self.workspace.tell_held();
        }
        outcome
    }

    pub(crate) fn settle<T: Settles>(&mut self, outcome: Result<T, Error>) -> Result<T, Error> {
        let outcome = self.said(outcome);
        self.announce_typing();
        if let Ok(done) = &outcome {
            self.notify(&done.changes());
        }
        self.release_unfollowed();
        outcome
    }
}

pub(crate) type Stamped = (Applied, i64);

pub(crate) fn stamped((applied, revision): Stamped) -> BridgeApplied {
    BridgeApplied {
        revision,
        ..applied.mirror()
    }
}

pub(crate) fn names_files(asked: &BridgeMutation) -> bool {
    [&asked.cell, &asked.from]
        .into_iter()
        .flatten()
        .any(|cell| cell.kind == BridgeCellKind::Files)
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

impl<T> Settles for (Option<Applied>, T) {
    fn changes(&self) -> Vec<Changed> {
        self.0.as_ref().map(Settles::changes).unwrap_or_default()
    }
}

impl Settles for Vec<Ran> {
    fn changes(&self) -> Vec<Changed> {
        self.iter().flat_map(Settles::changes).collect()
    }
}

impl Settles for RowsDone {
    fn changes(&self) -> Vec<Changed> {
        let applied = self.applied.iter().flat_map(Settles::changes);
        applied.chain(self.ran.changes()).collect()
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
        guard.workspace.writing_from(0);
        let claimed = guard.claim_runner();
        drop(guard);
        if claimed {
            crate::app_query::start(self.shared);
        }
    }
}

#[derive(Clone)]
pub(crate) struct Door(Weak<Mutex<Inner>>, Life);

impl Door {
    pub(crate) fn life(&self) -> &Life {
        &self.1
    }

    pub(crate) fn open(&self) -> Result<LiquidWorkspace, String> {
        let state = self.0.upgrade();
        state
            .map(|state| LiquidWorkspace::shared(state, self.1.clone()))
            .ok_or_else(|| "The Workspace is closed.".into())
    }
}

impl LiquidWorkspace {
    pub(crate) fn door(&self) -> Door {
        Door(Arc::downgrade(&self.inner), self.life.clone())
    }

    pub(crate) fn state(&self) -> Result<State<'_>, String> {
        state_of(&self.inner)
    }

    pub(crate) fn writable(&self) -> Result<State<'_>, Error> {
        if self.read_only {
            return Err(Error::Refused(READ_ONLY.into()));
        }
        let mut state = open_state(&self.inner).map_err(Error::Storage)?;
        state.workspace.writing_from(self.window);
        let _ = state.finish_typing();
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
        self.change_at(change).map(|(applied, _)| applied)
    }

    pub(crate) fn change_at(
        &self,
        change: impl FnOnce(&mut Workspace<Replica>, &Actor) -> Result<Applied, Error>,
    ) -> Result<Stamped, Error> {
        let mut inner = self.writable()?;
        let owner = inner.owner();
        let outcome = change(&mut inner.workspace, &owner);
        let applied = inner.settle(outcome)?;
        Ok((applied, inner.workspace.edit_revision()))
    }

    pub(crate) fn change_with<T>(
        &self,
        change: impl FnOnce(&mut Workspace<Replica>, &Actor) -> Result<(Option<Applied>, T), Error>,
    ) -> Result<T, String> {
        let mut inner = self.writable().map_err(message)?;
        let owner = inner.owner();
        let outcome = change(&mut inner.workspace, &owner);
        inner
            .settle(outcome)
            .map(|(_, shown)| shown)
            .map_err(message)
    }

    pub(crate) fn change_start<T>(
        &self,
        change: impl FnOnce(&mut Workspace<Replica>) -> Result<T, Error>,
    ) -> Result<T, String> {
        let mut inner = self.writable().map_err(message)?;
        let changed = change(&mut inner.workspace);
        let changed = inner.said(changed).map_err(message)?;
        inner.notify(&[Changed::Starts]);
        Ok(changed)
    }

    pub(crate) fn change_maybe(
        &self,
        change: impl FnOnce(&mut Workspace<Replica>, &Actor) -> Result<Option<Applied>, Error>,
    ) -> Result<Option<Applied>, String> {
        match self.change(|workspace, actor| change(workspace, actor)?.ok_or(Error::NoChange)) {
            Ok(applied) => Ok(Some(applied)),
            Err(Error::NoChange) => Ok(None),
            Err(error) => Err(message(error)),
        }
    }

    pub(crate) fn done(&self, mutation: Mutation) -> Result<Applied, String> {
        self.mutate(mutation).map_err(message)
    }

    pub(crate) fn link_row(&self, asked: &BridgeMutation) -> Result<Stamped, Error> {
        let link = given(&asked.link, "link").map_err(Error::Refused)?;
        let cell = cell_of(asked)?;
        self.change_at(|workspace, owner| {
            workspace.check_cell_edit(asked.version, &cell.0, &cell.1, &cell.2)?;
            workspace.link_row(owner.clone(), Origin::Ui, cell, &link, asked.on)
        })
    }

    pub(crate) fn change_files(&self, asked: &BridgeMutation) -> Result<Stamped, Error> {
        let not_alone = || Error::Refused(FILES_ALONE.into());
        let files = |cell: &Option<BridgeCell>| match cell {
            Some(cell) if cell.kind == BridgeCellKind::Files => {
                each(&cell.files, BridgeMedia::to_core).map_err(Error::Refused)
            }
            Some(cell) if cell.kind != BridgeCellKind::Empty => Err(not_alone()),
            _ => Ok(Vec::new()),
        };
        let (cell, add, remove) = (cell_of(asked)?, files(&asked.cell)?, files(&asked.from)?);
        if !asked.cells.is_empty() || asked.sub.is_some() || remove.len() > 1 {
            return Err(not_alone());
        }
        let equal_before = usize::try_from(asked.at).map_err(|_| not_alone())?;
        let remove = remove.first().map(|gone| (gone, equal_before));
        self.change_at(|workspace, owner| {
            workspace.change_files(owner.clone(), Origin::Ui, cell, add, remove)
        })
    }

    pub(crate) fn ensure(&self, mutation: Mutation) -> Result<(), String> {
        match self.mutate(mutation) {
            Ok(_) | Err(Error::NoChange) => Ok(()),
            Err(error) => Err(message(error)),
        }
    }

    pub(crate) fn mutate(&self, mutation: Mutation) -> Result<Applied, Error> {
        self.mutate_at(mutation, None).map(|(applied, _)| applied)
    }

    pub(crate) fn mutate_at(
        &self,
        mut mutation: Mutation,
        asked: Option<&BridgeMutation>,
    ) -> Result<Stamped, Error> {
        if self.read_only {
            return Err(Error::Refused(READ_ONLY.into()));
        }
        let mut inner = open_state(&self.inner).map_err(Error::Storage)?;
        if matches!(mutation, Mutation::AllowAgentGrant { .. }) {
            inner.end_unlisted_here()?;
        }
        if asked.is_some_and(|m| m.on)
            && let Mutation::EditDrawing {
                page,
                block,
                change,
                ..
            } = &mut mutation
        {
            inner.workspace.keep_drawing_frames(page, block, change)?;
        }
        if let Mutation::RemoveViews { page, first, last } = &mutation
            && let Some(asked) = asked.filter(|m| !m.views.is_empty())
            && !inner
                .workspace
                .view_run(page, first, last)?
                .is_some_and(|run| {
                    run.iter()
                        .map(|view| view.id.as_str())
                        .eq(asked.views.iter().map(String::as_str))
                })
        {
            return Err(Error::Refused(
                "the selection changed. Select the Blocks again".into(),
            ));
        }
        inner.workspace.writing_from(self.window);
        if let Some(asked) = asked.filter(|m| m.version != 0) {
            inner
                .workspace
                .check_edit(asked.version, &mut mutation, asked.field.as_deref())?;
            let stale = || Error::Refused(BLOCK_CHANGED.into());
            let target = match &mutation {
                Mutation::EditSection { page, block, .. }
                | Mutation::EditText { page, block, .. } => Some((page, block.clone())),
                Mutation::CopyBlock {
                    source: page, view, ..
                }
                | Mutation::BreakSection { page, view, .. }
                | Mutation::TurnIntoCode { page, view, .. }
                | Mutation::TurnIntoMath { page, view, .. }
                | Mutation::PasteMarkdown { page, view, .. } => {
                    let shown = inner.workspace.view(page, view)?.ok_or(Error::NotFound)?;
                    Some((page, shown.block))
                }
                Mutation::JoinSection { page, view } => {
                    let index = usize::try_from(asked.at).map_err(|_| stale())?;
                    let pair = inner.workspace.views(page, index.saturating_sub(1), 2)?;
                    let [upper, lower] = pair.as_slice() else {
                        return Err(stale());
                    };
                    if &lower.id != view || Some(upper.block.as_str()) != asked.block.as_deref() {
                        return Err(stale());
                    }
                    Some((page, upper.block.clone()))
                }
                _ => None,
            };
            if let Some((page, block)) = target {
                let resource = BridgeResource::of(&Changed::Block(page.clone(), block));
                if inner.subscriptions.standing(resource).seq + 1 != asked.version {
                    return Err(stale());
                }
            }
        }
        let resting = inner.workspace.typing_rests_in().is_none();
        let request = Request {
            actor: inner.owner(),
            origin: Origin::Ui,
            mutation,
        };
        let applied = if let Some(view) = asked.and_then(|m| m.replace.as_ref()) {
            let view = given(view, "replace").map_err(Error::Refused)?;
            inner.finish_typing()?;
            inner.workspace.insert(request, Some(&view))
        } else {
            inner.workspace.type_into(request)
        };
        match &inner.typing {
            Some(waker) if resting && inner.workspace.typing_rests_in().is_some() => {
                let _ = waker.send(());
            }
            Some(_) => {}
            None => drop(inner.finish_typing()),
        }
        let applied = inner.settle(applied)?;
        Ok((applied, inner.workspace.edit_revision()))
    }
}

impl Drop for LiquidWorkspace {
    fn drop(&mut self) {
        if !self.owns_threads {
            return;
        }
        self.life.end();
        for (_, answering) in locked(&self.inner).answering.drain() {
            answering.end();
        }
        self.channel = None;
        let views = {
            let mut inner = locked(&self.inner);
            inner.closing = true;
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
        inner.session = None;
    }
}
