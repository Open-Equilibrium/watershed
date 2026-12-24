use std::collections::{HashMap, HashSet};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, Change, ChangeHash};

use crate::copies::{Copies, Open};
use crate::inverse::{self, Taken};
use crate::revision::{Part, Parts, batch_after, revertable, together};
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{
    Action, ActionId, Actor, Applied, BlockId, CopiedRun, Document, Error, Left, Mutation,
    Operation, Origin, PageId, Permission, RevertKind, section,
};

type TakenIn = (Vec<Document>, Taken);
type OpenIn = (Document, Open);

#[derive(Default)]
struct Past {
    actions: Vec<Action>,
    ended: bool,
    at: usize,
    undone: HashSet<ActionId>,
    foreign: HashSet<Document>,
    passed: Vec<ActionId>,
    followed: usize,
    copies: HashMap<Document, Copies>,
    stands: Vec<CopiedRun>,
}

impl Past {
    fn chosen(&self, ids: &[ActionId]) -> Result<Vec<Action>, Error> {
        let chosen = self
            .actions
            .iter()
            .filter(|action| ids.contains(&action.id));
        let chosen: Vec<Action> = chosen.cloned().collect();
        if chosen.len() == ids.len() {
            Ok(chosen)
        } else {
            Err(Error::NotFound)
        }
    }

    fn follow(&mut self) {
        for action in &self.actions[self.followed..] {
            for (document, change) in &action.changes {
                let copies = self.copies.entry(document.clone()).or_default();
                copies.read(*change);
            }
            if let Operation::Revert { copied, .. } | Operation::Restore { copied, .. } =
                &action.operation
            {
                for run in copied {
                    let copies = self.copies.entry(run.document.clone()).or_default();
                    copies.follow(run);
                }
            }
        }
        self.followed = self.actions.len();
        if self.ended {
            self.copies.values_mut().for_each(Copies::end);
        }
    }

    fn stand(&mut self, stands: Vec<CopiedRun>) {
        for run in &stands {
            let copies = self.copies.entry(run.document.clone()).or_default();
            copies.follow_newer(run);
        }
        self.stands.extend(stands);
    }

    fn pass(&mut self) {
        self.at += 1;
        self.foreign.clear();
    }
}

struct Undos<'a> {
    reverted: HashMap<&'a ActionId, &'a [ActionId]>,
    by: HashMap<&'a ActionId, &'a ActionId>,
    within: HashMap<&'a ActionId, bool>,
}

impl<'a> Undos<'a> {
    fn of(recent: &'a [Action]) -> Self {
        let mut undos = Self {
            reverted: HashMap::new(),
            by: HashMap::new(),
            within: HashMap::new(),
        };
        for action in recent {
            if let Operation::Revert { reverted, .. } = &action.operation {
                undos.reverted.insert(&action.id, reverted);
                for id in reverted {
                    undos.by.entry(id).or_insert(&action.id);
                }
            }
        }
        undos
    }

    fn brought_back(&self, id: &'a ActionId) -> HashSet<&'a ActionId> {
        let mut found = HashSet::new();
        let mut open = vec![id];
        while let Some(id) = open.pop() {
            #[cfg(test)]
            crate::tests::worked(1);
            let undone = self.reverted.get(id).copied().unwrap_or_default().iter();
            let undone: Option<Vec<_>> = undone.map(|undo| self.reverted.get(undo)).collect();
            match undone.filter(|undone| !undone.is_empty()) {
                Some(undone) => open.extend(undone.into_iter().copied().flatten()),
                None => {
                    found.insert(id);
                }
            }
        }
        found
    }

    fn carrier(&mut self, id: &'a ActionId, wanted: &HashSet<&ActionId>) -> ActionId {
        let mut current = id;
        for _ in 0..self.reverted.len() {
            let redo = self.by.get(current).and_then(|undo| self.by.get(undo));
            let Some(redo) = redo.copied() else {
                break;
            };
            let known = self.within.get(redo).copied();
            let within = known.unwrap_or_else(|| self.brought_back(redo).is_subset(wanted));
            self.within.insert(redo, within);
            if !within {
                break;
            }
            current = redo;
        }
        current.clone()
    }
}

fn oldest_first<'a>(
    actions: impl DoubleEndedIterator<Item = &'a Action>,
    document: &Document,
) -> Vec<ChangeHash> {
    let changes = actions.rev().flat_map(|action| &action.changes);
    changes
        .filter(|(kept, _)| kept == document)
        .map(|(_, hash)| *hash)
        .collect()
}

fn loaded_changes(doc: &mut AutoCommit, hashes: &[ChangeHash]) -> Result<Vec<Change>, Error> {
    hashes
        .iter()
        .map(|hash| doc.get_change_by_hash(hash).ok_or(Error::Purged))
        .collect()
}

pub(crate) fn left_standing<'a>(
    actions: impl Iterator<Item = &'a Action> + Clone,
) -> HashSet<&'a ActionId> {
    let reverted = |action: &'a Action| match &action.operation {
        Operation::Revert { reverted, .. } => Some(reverted),
        _ => None,
    };
    let reverts = actions
        .clone()
        .filter_map(|action| Some((&action.id, reverted(action)?)));
    let reverts: HashMap<&ActionId, &Vec<ActionId>> = reverts.collect();
    let mut standing: HashSet<&ActionId> = actions.clone().map(|action| &action.id).collect();
    for action in actions.clone() {
        let Some(targets) = reverted(action).filter(|_| standing.contains(&action.id)) else {
            continue;
        };
        let mut open: Vec<(&ActionId, bool)> = targets.iter().map(|id| (id, false)).collect();
        while let Some((id, stands)) = open.pop() {
            let changed = match stands {
                true => standing.insert(id),
                false => standing.remove(id),
            };
            if let Some(targets) = reverts.get(id).filter(|_| changed) {
                open.extend(targets.iter().map(|id| (id, !stands)));
            }
        }
    }
    let known: HashSet<&ActionId> = actions.clone().map(|action| &action.id).collect();
    for action in actions {
        if reverted(action).is_some_and(|targets| targets.iter().all(|id| known.contains(id))) {
            standing.remove(&action.id);
        }
    }
    standing
}

impl<S: Store> Workspace<S> {
    pub fn revert(&mut self, actor: &Actor, ids: &[ActionId]) -> Result<Applied, Error> {
        self.permit(actor)?;
        let (actions, mut past) = self.carried(ids)?;
        self.revert_actions(actor, &actions, RevertKind::Revert, &mut past)
    }

    pub(crate) fn try_revert(&mut self, ids: &[ActionId]) -> Result<(), Error> {
        let (actions, mut past) = self.carried(ids)?;
        let (stepped, parts) = self.stepped(&actions, &[])?;
        let taken = self.take_back(&actions, &mut past, &stepped, &parts);
        self.rollback();
        match taken? {
            (_, taken) if !taken.changed => Err(taken.unwritten()),
            _ => Ok(()),
        }
    }

    fn stepped(
        &mut self,
        actions: &[Action],
        replayed: &[Action],
    ) -> Result<(Vec<Document>, Parts), Error> {
        let mut stepped: Vec<Document> = Vec::new();
        for (document, _) in actions.iter().flat_map(|action| &action.changes) {
            if !stepped.contains(document) {
                stepped.push(document.clone());
            }
        }
        let mut parts = Parts::new();
        for document in &stepped {
            let hashes = oldest_first(actions.iter().chain(replayed), document);
            if let Some(part) = self.part_of(document, &hashes)? {
                parts.insert(document.clone(), part);
            }
        }
        Ok((stepped, parts))
    }

    fn carried(&mut self, ids: &[ActionId]) -> Result<(Vec<Action>, Past), Error> {
        let mut past = Past::default();
        self.reach(&mut past, ids)?;
        let mut carriers: Vec<ActionId> = Vec::new();
        let mut undos = Undos::of(&past.actions);
        let wanted = ids.iter().flat_map(|id| undos.brought_back(id));
        let wanted: HashSet<&ActionId> = wanted.collect();
        for id in ids {
            let carried = undos.carrier(id, &wanted);
            if !carriers.contains(&carried) {
                carriers.push(carried);
            }
        }
        let actions = past.chosen(&carriers)?;
        if actions.iter().any(|action| !revertable(action)) {
            return Err(Error::Purged);
        }
        Ok((actions, past))
    }

    fn revert_actions(
        &mut self,
        actor: &Actor,
        actions: &[Action],
        kind: RevertKind,
        past: &mut Past,
    ) -> Result<Applied, Error> {
        if actions
            .iter()
            .any(|action| action.changes.is_empty() || !self.kept(action))
        {
            return Err(Error::Purged);
        }
        let replayed = match kind {
            RevertKind::Redo => {
                let Operation::Revert { reverted, .. } = &actions[0].operation else {
                    return Err(Error::Purged);
                };
                self.reach(past, reverted)?;
                let group = past.chosen(reverted)?;
                if group
                    .iter()
                    .any(|action| action.changes.is_empty() || !self.kept(action))
                {
                    return Err(Error::Purged);
                }
                group
            }
            RevertKind::Undo | RevertKind::Revert => actions.to_vec(),
        };
        let affected: Vec<ActionId> = replayed.iter().map(|action| action.id.clone()).collect();
        self.readable_after(&affected)?;
        let (stepped, mut parts) = self.stepped(actions, &replayed)?;
        let before = self.indexed(&stepped, &parts)?;
        let rows = self.rows_of(&stepped, &parts)?;
        let repositories = self.repositories()?;
        let id = ActionId::new()?;
        let passed = past.passed.clone();
        let action = |copied| Action {
            id,
            actor: actor.clone(),
            origin: Origin::Ui,
            permission: Permission::Owner,
            operation: Operation::Revert {
                reverted: actions.iter().map(|action| action.id.clone()).collect(),
                kind,
                copied,
                passed,
            },
            changes: Vec::new(),
            heads: Vec::new(),
            at: 0,
            approver: None,
            quiet: false,
        };
        let written =
            self.take_back(actions, past, &stepped, &parts)
                .and_then(|(mut touched, taken)| {
                    if !taken.changed && kind == RevertKind::Revert {
                        return Err(taken.unwritten());
                    }
                    self.refuse_repository_clash(&repositories)?;
                    touched.extend(self.remark_row_pages(&stepped, &rows, &mut parts)?);
                    let left = Left { cells: taken.left };
                    let action = action(taken.copied);
                    self.settle((action, left), touched, before, &parts)
                });
        if written.is_err() {
            self.rollback();
        }
        written
    }

    fn take_back(
        &mut self,
        actions: &[Action],
        past: &mut Past,
        documents: &[Document],
        parts: &Parts,
    ) -> Result<TakenIn, Error> {
        loop {
            past.follow();
            match self.taken_back(actions, &past.copies, documents, parts)? {
                Ok((touched, mut taken)) => {
                    if !self.written(&touched) {
                        let unwritten = taken.unwritten();
                        past.stand(taken.copied);
                        return Err(unwritten);
                    }
                    taken.copied.extend(past.stands.iter().cloned());
                    return Ok((touched, taken));
                }
                Err((document, open)) => {
                    self.rollback();
                    self.read_until(past, &document, open)?;
                }
            }
        }
    }

    fn taken_back(
        &mut self,
        actions: &[Action],
        copies: &HashMap<Document, Copies>,
        documents: &[Document],
        parts: &Parts,
    ) -> Result<Result<TakenIn, OpenIn>, Error> {
        let tables: Vec<BlockId> = self
            .every_table()?
            .into_iter()
            .map(|table| table.id)
            .collect();
        let none = Copies::none();
        let mut touched = documents.to_vec();
        let mut sections: Vec<(PageId, BlockId)> = Vec::new();
        let mut all = Taken::default();
        for document in documents {
            let doc = self.doc(document)?;
            let changes = loaded_changes(doc, &oldest_first(actions.iter(), document))?;
            let copies = copies.get(document).unwrap_or(&none);
            let taken = match inverse::take_back(doc, document, &changes, copies)? {
                Ok(taken) => taken,
                Err(open) => return Ok(Err((document.clone(), open))),
            };
            all.copied.extend(taken.copied);
            all.changed |= taken.changed;
            all.left += taken.left;
            if let Document::Page(page) = document {
                let migrated = match parts.get(document) {
                    Some(Part::Texts(blocks)) => section::migrate_texts(doc, blocks)?,
                    Some(Part::Entries(ids))
                        if !section::any_legacy(doc, ids.iter().map(String::as_str)) =>
                    {
                        crate::entry_map::complete(doc)?;
                        let blocks: Vec<BlockId> =
                            ids.iter().map(|id| BlockId::stored(id)).collect();
                        section::migrate_texts(doc, &blocks)?
                    }
                    _ => {
                        let migrated = section::migrate_page(doc)?;
                        crate::workspace_table::adopt_views(doc, &tables)?;
                        crate::entry_map::complete(doc)?;
                        migrated
                    }
                };
                sections.extend(migrated.into_iter().map(|block| (page.clone(), block)));
            }
        }
        for (page, block) in &sections {
            if self.register_section(page, block)? {
                touched.push(Document::Workspace);
            }
        }
        self.relink(&tables, &mut touched)?;
        Ok(Ok((touched, all)))
    }

    fn relink(&mut self, before: &[BlockId], touched: &mut Vec<Document>) -> Result<(), Error> {
        let before: HashSet<&BlockId> = before.iter().collect();
        let after = self.every_table()?.into_iter().map(|table| table.id);
        let back = after.filter(|table| !before.contains(table));
        let changed = touched.iter().filter_map(|document| match document {
            Document::Table(table) => Some(table.clone()),
            _ => None,
        });
        for table in changed.chain(back).collect::<HashSet<_>>() {
            self.relink_table(&table)?;
        }
        if self.written(&[Document::Workspace]) && !touched.contains(&Document::Workspace) {
            touched.push(Document::Workspace);
        }
        Ok(())
    }

    pub(crate) fn written(&self, documents: &[Document]) -> bool {
        documents.iter().any(|document| {
            let loaded = self.docs.get(document);
            loaded.is_some_and(|loaded| loaded.doc.pending_ops() > 0)
        })
    }

    fn settle(
        &mut self,
        (action, left): (Action, Left),
        mut touched: Vec<Document>,
        before: HashSet<(crate::Found, String)>,
        parts: &Parts,
    ) -> Result<Applied, Error> {
        touched.sort_by_key(Document::key);
        touched.dedup();
        let (mut changed, mut index) = self.reindex(&touched, before, parts)?;
        self.refresh_shown_values(&mut touched, &mut changed, &mut index)?;
        changed.push(crate::Changed::Reviews);
        touched.sort_by_key(Document::key);
        touched.dedup();
        let id = action.id.clone();
        self.record(action, &touched, Vec::new(), index)?;
        Ok(Applied {
            action: id,
            created: None,
            changed,
            ran: Vec::new(),
            left,
        })
    }

    fn read_on(&mut self, past: &mut Past) -> Result<(), Error> {
        let before = past.actions.last().map(|action| &action.id);
        let page = self
            .store
            .history(before, batch_after(past.actions.len()))?;
        past.ended = page.is_empty();
        past.actions.extend(page);
        Ok(())
    }

    fn read_until(
        &mut self,
        past: &mut Past,
        document: &Document,
        mut open: Open,
    ) -> Result<(), Error> {
        loop {
            self.read_on(past)?;
            past.follow();
            let doc = self.doc(document)?;
            let copies = past.copies.get(document);
            if copies.is_none_or(|copies| open.settled(doc, copies)) {
                return Ok(());
            }
        }
    }

    fn reach(&mut self, past: &mut Past, ids: &[ActionId]) -> Result<(), Error> {
        let mut missing: HashSet<&ActionId> = ids.iter().collect();
        let mut read = 0;
        loop {
            for action in &past.actions[read..] {
                missing.remove(&action.id);
            }
            read = past.actions.len();
            if missing.is_empty() || past.ended {
                return Ok(());
            }
            self.read_on(past)?;
        }
    }

    fn next_own(&mut self, actor: &Actor, past: &mut Past) -> Result<Option<Action>, Error> {
        loop {
            let Some(action) = past.actions.get(past.at) else {
                if past.ended {
                    return Ok(None);
                }
                self.read_on(past)?;
                continue;
            };
            if let Operation::Revert {
                reverted, passed, ..
            } = &action.operation
                && !past.undone.contains(&action.id)
            {
                past.undone.extend(reverted.iter().chain(passed).cloned());
            }
            let by = match (&action.approver, &action.actor) {
                (Some(approver), _) => approver,
                (None, Actor::App { caller, .. }) => caller.as_ref(),
                (None, other) => other,
            };
            if by == actor && action.origin == Origin::Ui {
                return Ok(Some(action.clone()));
            }
            let documents = action.changes.iter().map(|(document, _)| document.clone());
            past.foreign.extend(documents);
            past.at += 1;
        }
    }

    pub fn undo(&mut self, actor: &Actor) -> Result<Option<Applied>, Error> {
        self.permit(actor)?;
        let mut past = Past::default();
        loop {
            let group = self.newest_to_undo(actor, &mut past)?;
            if group.is_empty() {
                return Ok(None);
            }
            match self.revert_actions(actor, &group, RevertKind::Undo, &mut past) {
                Err(error) => self.pass(error, &group, &mut past)?,
                Ok(applied) => return Ok(Some(applied)),
            }
        }
    }

    fn pass(&mut self, error: Error, group: &[Action], past: &mut Past) -> Result<(), Error> {
        let ids = || group.iter().map(|action| action.id.clone());
        let known = match error {
            Error::NoChange => true,
            Error::Conflict => ids().all(|id| self.told.contains(&id)),
            _ => false,
        };
        if known {
            past.passed.extend(ids());
            return Ok(());
        }
        if error == Error::Conflict {
            self.told.extend(ids());
        }
        Err(error)
    }

    fn newest_to_undo(&mut self, actor: &Actor, past: &mut Past) -> Result<Vec<Action>, Error> {
        let mut group: Vec<Action> = Vec::new();
        while let Some(action) = self.next_own(actor, past)? {
            let counts = !past.undone.contains(&action.id)
                && match &action.operation {
                    Operation::Mutation(Mutation::FollowConversationTitle { .. }) => false,
                    Operation::Mutation(_) | Operation::Restore { .. } | Operation::App { .. } => {
                        true
                    }
                    Operation::Revert { kind, .. } => *kind != RevertKind::Undo,
                    _ => false,
                }
                && self.kept(&action);
            let joins = counts
                && group.last().is_none_or(|newer| {
                    let mut changes = group.iter().flat_map(|member| &member.changes);
                    let shared = changes.any(|(document, _)| past.foreign.contains(document));
                    !shared && together(newer, &action)
                });
            if !joins && !group.is_empty() {
                break;
            }
            past.pass();
            if joins {
                group.push(action);
            }
        }
        Ok(group)
    }

    pub fn redo(&mut self, actor: &Actor) -> Result<Option<Applied>, Error> {
        self.permit(actor)?;
        let mut past = Past::default();
        while let Some(undo) = self.newest_to_redo(actor, &mut past)? {
            let group = [undo];
            match self.revert_actions(actor, &group, RevertKind::Redo, &mut past) {
                Err(error) => self.pass(error, &group, &mut past)?,
                Ok(applied) => return Ok(Some(applied)),
            }
        }
        Ok(None)
    }

    fn newest_to_redo(&mut self, actor: &Actor, past: &mut Past) -> Result<Option<Action>, Error> {
        while let Some(action) = self.next_own(actor, past)? {
            let passed = past.undone.contains(&action.id)
                || matches!(action.operation, Operation::Keep { .. });
            if !passed && !self.kept(&action) {
                return Ok(None);
            }
            match &action.operation {
                _ if passed => {}
                Operation::Mutation(Mutation::FollowConversationTitle { .. })
                | Operation::Revert {
                    kind: RevertKind::Redo,
                    ..
                } => {}
                Operation::Revert {
                    kind: RevertKind::Undo,
                    ..
                } => {
                    past.pass();
                    return Ok(Some(action));
                }
                _ => return Ok(None),
            }
            past.pass();
        }
        Ok(None)
    }
}
