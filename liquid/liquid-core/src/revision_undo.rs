use std::collections::HashSet;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, Change, ChangeHash};

use crate::inverse::{Copies, Inverse, unbroken};
use crate::revision::{Part, Parts, batch_after, revertable, together};
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{
    Action, ActionId, Actor, Applied, BlockId, Document, Error, Mutation, Operation, Origin,
    PageId, Permission, RevertKind, section,
};

enum Visit {
    Next,
    Take,
    Stop,
}

fn reverter<'a>(recent: &'a [Action], id: &ActionId) -> Option<&'a Action> {
    recent.iter().find(|action| {
        matches!(&action.operation, Operation::Revert { reverted, .. } if reverted.contains(id))
    })
}

fn carrier(recent: &[Action], id: &ActionId) -> ActionId {
    let mut current = id.clone();
    for _ in 0..recent.len() {
        let Some(undo) = reverter(recent, &current) else {
            break;
        };
        let Some(redo) = reverter(recent, &undo.id) else {
            break;
        };
        current = redo.id.clone();
    }
    current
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
    later: impl Iterator<Item = &'a Action>,
    document: Option<&Document>,
) -> HashSet<&'a ActionId> {
    let mut standing = HashSet::new();
    let mut elsewhere = HashSet::new();
    for action in later {
        if document.is_some_and(|document| action.changes.iter().all(|(kept, _)| kept != document))
        {
            elsewhere.insert(&action.id);
            continue;
        }
        if let Operation::Revert { reverted, .. } = &action.operation
            && reverted
                .iter()
                .all(|id| standing.contains(id) || elsewhere.contains(id))
        {
            for id in reverted {
                standing.remove(id);
            }
        } else {
            standing.insert(&action.id);
        }
    }
    standing
}

impl<S: Store> Workspace<S> {
    pub fn revert(&mut self, actor: &Actor, ids: &[ActionId]) -> Result<Applied, Error> {
        self.permit(actor)?;
        let recent = self.reaching(ids)?;
        let mut carriers: Vec<ActionId> = Vec::new();
        for id in ids {
            let carried = carrier(&recent, id);
            if !carriers.contains(&carried) {
                carriers.push(carried);
            }
        }
        let actions = self.actions(&carriers)?;
        if actions.iter().any(|action| !revertable(action)) {
            return Err(Error::Purged);
        }
        self.revert_actions(actor, &actions, RevertKind::Revert)
    }

    fn revert_actions(
        &mut self,
        actor: &Actor,
        actions: &[Action],
        kind: RevertKind,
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
                let group = self.actions(reverted)?;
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
        let recent = self.reaching(&actions.iter().map(|a| a.id.clone()).collect::<Vec<_>>())?;
        let mut stepped: Vec<Document> = Vec::new();
        for (document, _) in actions.iter().flat_map(|action| &action.changes) {
            if !stepped.contains(document) {
                stepped.push(document.clone());
            }
        }
        let mut parts = Parts::new();
        for document in &stepped {
            let hashes = oldest_first(actions.iter().chain(&replayed), document);
            if let Some(part) = self.part_of(document, &hashes)? {
                parts.insert(document.clone(), part);
            }
        }
        let before = self.indexed(&stepped, &parts)?;
        let repositories = self.repositories()?;
        let action = Action {
            id: ActionId::new()?,
            actor: actor.clone(),
            origin: Origin::Ui,
            permission: Permission::Owner,
            operation: Operation::Revert {
                reverted: actions.iter().map(|action| action.id.clone()).collect(),
                kind,
            },
            changes: Vec::new(),
            heads: Vec::new(),
            at: 0,
            approver: None,
        };
        let written = self
            .take_back(actions, &recent, &stepped, &parts)
            .and_then(|touched| {
                self.refuse_repository_clash(&repositories)?;
                self.settle(action, &stepped, touched, before, &parts)
            });
        if written.is_err() {
            self.rollback();
        }
        written
    }

    fn copies_since(
        &mut self,
        document: &Document,
        later: &[Action],
        recent: &[Action],
    ) -> Result<Vec<Copies>, Error> {
        let mut copies = Vec::new();
        for action in later.iter().rev() {
            let made = oldest_first(std::iter::once(action), document);
            if made.is_empty() {
                continue;
            }
            copies.extend(match &action.operation {
                Operation::Revert { reverted, .. } => {
                    let reverted = recent.iter().filter(|action| reverted.contains(&action.id));
                    let reverted = oldest_first(reverted, document);
                    let doc = self.doc(document)?;
                    let reverted = loaded_changes(doc, &reverted)?;
                    Copies::of_revert(&reverted, &loaded_changes(doc, &made)?)
                }
                Operation::Restore { to, .. } => {
                    let then = self.heads_at(std::slice::from_ref(document), to)?;
                    let made = loaded_changes(self.doc(document)?, &made)?;
                    let then = then.into_iter().next();
                    then.and_then(|(_, heads)| Copies::of_restore(heads, &made))
                }
                _ => None,
            });
        }
        Ok(copies)
    }

    fn take_back(
        &mut self,
        actions: &[Action],
        recent: &[Action],
        documents: &[Document],
        parts: &Parts,
    ) -> Result<Vec<Document>, Error> {
        let tables: Vec<BlockId> = self.tables()?.into_iter().map(|table| table.id).collect();
        let newest = recent
            .iter()
            .position(|action| actions.iter().any(|taken| taken.id == action.id));
        let later = &recent[..newest.unwrap_or_default()];
        let mut touched = documents.to_vec();
        let mut sections: Vec<(PageId, BlockId)> = Vec::new();
        for document in documents {
            let doc = self.doc(document)?;
            let changes = loaded_changes(doc, &oldest_first(actions.iter(), document))?;
            let nothing_stands = left_standing(later.iter().rev(), Some(document)).is_empty();
            let as_it_was = if nothing_stands {
                Inverse::of(doc, &changes, None)
            } else {
                Err(Error::Conflict)
            };
            let inverse = match as_it_was {
                Err(Error::Conflict) => {
                    let copies = self.copies_since(document, later, recent)?;
                    Inverse::of(self.doc(document)?, &changes, Some(&copies))?
                }
                as_it_was => as_it_was?,
            };
            let doc = self.doc(document)?;
            inverse.write(doc)?;
            if let Document::Page(page) = document {
                let migrated = match parts.get(document) {
                    Some(Part::Texts(blocks)) => section::migrate_texts(doc, blocks)?,
                    Some(Part::Entries(ids))
                        if !section::any_legacy(doc, ids.iter().map(String::as_str)) =>
                    {
                        let blocks: Vec<BlockId> =
                            ids.iter().map(|id| BlockId::stored(id)).collect();
                        section::migrate_texts(doc, &blocks)?
                    }
                    _ => {
                        let migrated = section::migrate_page(doc)?;
                        crate::workspace_table::adopt_views(doc, &tables)?;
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
        let written = touched.iter().any(|document| {
            let loaded = self.docs.get(document);
            loaded.is_some_and(|loaded| loaded.doc.pending_ops() > 0)
        });
        if written {
            Ok(touched)
        } else {
            Err(Error::NoChange)
        }
    }

    fn settle(
        &mut self,
        action: Action,
        documents: &[Document],
        mut touched: Vec<Document>,
        before: HashSet<(crate::Found, String)>,
        parts: &Parts,
    ) -> Result<Applied, Error> {
        let (mut changed, mut index) = self.reindex(documents, before, parts)?;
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
        })
    }

    fn own_newest_first(
        &mut self,
        actor: &Actor,
        mut visit: impl FnMut(&Action, &HashSet<ActionId>, bool, &HashSet<Document>) -> Visit,
    ) -> Result<Option<Action>, Error> {
        self.permit(actor)?;
        let mut undone = HashSet::new();
        let mut foreign: HashSet<Document> = HashSet::new();
        let mut before: Option<ActionId> = None;
        let mut read = 0;
        loop {
            let page = self.store.history(before.as_ref(), batch_after(read))?;
            read += page.len();
            let Some(last) = page.last() else {
                return Ok(None);
            };
            before = Some(last.id.clone());
            for action in page {
                if let Operation::Revert { reverted, .. } = &action.operation
                    && !undone.contains(&action.id)
                {
                    undone.extend(reverted.iter().cloned());
                }
                let by = match (&action.approver, &action.actor) {
                    (Some(approver), _) => approver,
                    (None, Actor::App { caller, .. }) => caller.as_ref(),
                    (None, other) => other,
                };
                if by != actor || action.origin != Origin::Ui {
                    foreign.extend(action.changes.iter().map(|(document, _)| document.clone()));
                    continue;
                }
                let kept = self.kept(&action);
                let verdict = visit(&action, &undone, kept, &foreign);
                foreign.clear();
                match verdict {
                    Visit::Next => {}
                    Visit::Take => return Ok(Some(action)),
                    Visit::Stop => return Ok(None),
                }
            }
        }
    }

    pub fn undo(&mut self, actor: &Actor) -> Result<Option<Applied>, Error> {
        self.first_with_effect(
            |this, passed| {
                let group = this.newest_to_undo(actor, passed)?;
                Ok((group, RevertKind::Undo))
            },
            actor,
        )
    }

    fn first_with_effect(
        &mut self,
        mut next: impl FnMut(&mut Self, &HashSet<ActionId>) -> Result<(Vec<Action>, RevertKind), Error>,
        actor: &Actor,
    ) -> Result<Option<Applied>, Error> {
        let mut passed = HashSet::new();
        loop {
            let (group, kind) = next(self, &passed)?;
            if group.is_empty() {
                return Ok(None);
            }
            match self.revert_actions(actor, &group, kind) {
                Err(Error::NoChange) => passed.extend(group.into_iter().map(|action| action.id)),
                done => return done.map(Some),
            }
        }
    }

    fn newest_to_undo(
        &mut self,
        actor: &Actor,
        passed: &HashSet<ActionId>,
    ) -> Result<Vec<Action>, Error> {
        let mut group: Vec<Action> = Vec::new();
        self.own_newest_first(actor, |action, undone, kept, foreign| {
            let counts = kept
                && !undone.contains(&action.id)
                && !passed.contains(&action.id)
                && match &action.operation {
                    Operation::Mutation(Mutation::FollowConversationTitle { .. }) => false,
                    Operation::Mutation(_) | Operation::Restore { .. } | Operation::App { .. } => {
                        true
                    }
                    Operation::Revert { kind, .. } => *kind != RevertKind::Undo,
                    _ => false,
                };
            let shared = group
                .iter()
                .flat_map(|member| &member.changes)
                .any(|(document, _)| foreign.contains(document));
            match group.last() {
                None if counts => group.push(action.clone()),
                None => {}
                Some(newer) if counts && !shared && together(newer, action) => {
                    group.push(action.clone());
                }
                Some(_) => return Visit::Stop,
            }
            Visit::Next
        })?;
        while group.len() > 1 && !self.in_a_row(&group)? {
            group.pop();
        }
        Ok(group)
    }

    fn in_a_row(&mut self, group: &[Action]) -> Result<bool, Error> {
        let documents: HashSet<&Document> = group
            .iter()
            .flat_map(|action| action.changes.iter().map(|(document, _)| document))
            .collect();
        for document in documents {
            let doc = self.doc(document)?;
            if !unbroken(&loaded_changes(doc, &oldest_first(group.iter(), document))?) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub fn redo(&mut self, actor: &Actor) -> Result<Option<Applied>, Error> {
        self.first_with_effect(
            |this, passed| {
                let undo = this.newest_to_redo(actor, passed)?;
                Ok((undo.into_iter().collect(), RevertKind::Redo))
            },
            actor,
        )
    }

    fn newest_to_redo(
        &mut self,
        actor: &Actor,
        passed: &HashSet<ActionId>,
    ) -> Result<Option<Action>, Error> {
        self.own_newest_first(actor, |action, undone, kept, _| {
            if undone.contains(&action.id)
                || passed.contains(&action.id)
                || matches!(action.operation, Operation::Keep { .. })
            {
                return Visit::Next;
            }
            if !kept {
                return Visit::Stop;
            }
            match &action.operation {
                Operation::Mutation(Mutation::FollowConversationTitle { .. })
                | Operation::Revert {
                    kind: RevertKind::Redo,
                    ..
                } => Visit::Next,
                Operation::Revert {
                    kind: RevertKind::Undo,
                    ..
                } => Visit::Take,
                _ => Visit::Stop,
            }
        })
    }
}
