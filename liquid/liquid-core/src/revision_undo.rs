use std::collections::HashSet;

use automerge::transaction::CommitOptions;
use automerge::{AutoCommit, ChangeHash};

use crate::revision::{HISTORY_BATCH, revertable, together};
use crate::run_history::run_of;
use crate::store::Store;
use crate::workspace::{Recorded, Workspace, header};
use crate::{
    Action, ActionId, Actor, Applied, BlockId, Document, Error, Mutation, Operation, Origin,
    PageId, Permission, RevertKind, patch, section,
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

fn commit_step(
    fork: &mut AutoCommit,
    message: &str,
    document: &Document,
    documents: &mut Vec<Document>,
    recorded: &mut Recorded,
) -> Result<(), Error> {
    let options = CommitOptions::default().with_message(message.to_owned());
    let Some(made) = fork.commit_with(options) else {
        return Ok(());
    };
    let chunk = fork
        .get_change_by_hash(&made)
        .ok_or(Error::NotFound)?
        .bytes()
        .into_owned();
    if !documents.contains(document) {
        documents.push(document.clone());
    }
    recorded.merged.push((document.clone(), made, chunk));
    Ok(())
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
        for (document, hash) in actions.iter().flat_map(|action| &action.changes) {
            let doc = self.doc(document).map_err(|_| Error::Purged)?;
            let change = doc.get_change_by_hash(hash).ok_or(Error::Purged)?;
            let deps = change.deps().to_vec();
            let current = doc.get_heads();
            let undoes: HashSet<_> = patch::touched(&doc.diff(&deps, &[*hash]))
                .into_iter()
                .collect();
            let group: Vec<ChangeHash> = actions
                .iter()
                .flat_map(|member| &member.changes)
                .filter(|(kept, _)| kept == document)
                .map(|(_, member)| *member)
                .collect();
            let later = patch::touched(&doc.diff(&group, &current));
            if later.iter().any(|key| undoes.contains(key)) {
                return Err(Error::Conflict);
            }
        }
        let mut steps: Vec<(Document, Vec<ChangeHash>)> = Vec::new();
        for (document, hash) in replayed
            .iter()
            .flat_map(|action| action.changes.iter().rev())
        {
            match steps.iter_mut().find(|(kept, _)| kept == document) {
                Some((_, hashes)) => hashes.push(*hash),
                None => steps.push((document.clone(), vec![*hash])),
            }
        }
        let id = ActionId::new()?;
        let action = Action {
            id: id.clone(),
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
            quiet: false,
        };
        let message = header(&action);
        let mut documents = Vec::new();
        let anchors = (kind == RevertKind::Redo).then(|| actions[0].changes.clone());
        let stepped: Vec<Document> = steps.iter().map(|(document, _)| document.clone()).collect();
        let before = self.indexed(&stepped)?;
        let repositories = self.repositories()?;
        let merged = self
            .merge_reverts(steps, anchors.as_deref(), &message, &mut documents)
            .and_then(|recorded| {
                self.refuse_repository_clash(&repositories)?;
                self.settle(id, action, &documents, recorded, before)
            });
        if merged.is_err() {
            for document in &documents {
                self.docs.remove(document);
            }
        }
        let mut applied = merged?;
        if kind != RevertKind::Redo {
            let runs: Vec<&ActionId> = actions.iter().filter_map(run_of).collect();
            match self.stop_reverted(&runs) {
                Ok(changed) => applied.changed.extend(changed),
                Err(_) => applied.changed.push(crate::Changed::Asks),
            }
        }
        Ok(applied)
    }

    fn merge_reverts(
        &mut self,
        steps: Vec<(Document, Vec<ChangeHash>)>,
        anchors: Option<&[(Document, ChangeHash)]>,
        message: &str,
        documents: &mut Vec<Document>,
    ) -> Result<Recorded, Error> {
        let mut recorded = Recorded::default();
        let mut sections: Vec<(PageId, BlockId)> = Vec::new();
        let tables: Vec<BlockId> = self.tables()?.into_iter().map(|table| table.id).collect();
        for (document, hashes) in steps {
            let doc = self.doc(&document)?;
            let (Some(&newest), Some(&oldest)) = (hashes.first(), hashes.last()) else {
                continue;
            };
            let base = doc
                .get_change_by_hash(&oldest)
                .ok_or(Error::Purged)?
                .deps()
                .to_vec();
            let mut probe = doc.fork_at(&[newest])?;
            let between: HashSet<ChangeHash> = probe
                .get_changes(&base)
                .iter()
                .map(|change| change.hash())
                .collect();
            let expected: HashSet<ChangeHash> = hashes.iter().copied().collect();
            if between != expected {
                return Err(Error::Conflict);
            }
            let order: Vec<ChangeHash> = if anchors.is_some() {
                hashes.iter().rev().copied().collect()
            } else {
                hashes.clone()
            };
            let mut replay = Vec::new();
            for hash in order {
                let deps = doc
                    .get_change_by_hash(&hash)
                    .ok_or(Error::Purged)?
                    .deps()
                    .to_vec();
                replay.push(if anchors.is_some() {
                    probe.diff(&deps, &[hash])
                } else {
                    probe.diff(&[hash], &deps)
                });
            }
            let mut fork = match anchors {
                Some(anchors) => {
                    let anchor = anchors
                        .iter()
                        .rev()
                        .find(|(kept, _)| *kept == document)
                        .map(|(_, hash)| *hash)
                        .ok_or(Error::Purged)?;
                    doc.fork_at(&[anchor])?
                }
                None => probe,
            };
            let mut ids = patch::Ids::default();
            for patches in replay {
                patch::apply(&mut fork, &mut ids, patches)?;
                commit_step(&mut fork, message, &document, documents, &mut recorded)?;
            }
            if let Document::Page(page) = &document {
                for block in section::migrate_page(&mut fork)? {
                    sections.push((page.clone(), block));
                }
                crate::workspace_table::adopt_views(&mut fork, &tables)?;
                commit_step(&mut fork, message, &document, documents, &mut recorded)?;
            }
            if let Document::Table(table) = &document {
                crate::database::drop_revived_waits(&mut fork, doc, table)?;
                commit_step(&mut fork, message, &document, documents, &mut recorded)?;
            }
            doc.merge(&mut fork)?;
        }
        let mut registered = false;
        for (page, block) in &sections {
            registered |= self.register_section(page, block)?;
        }
        if registered {
            commit_step(
                self.doc(&Document::Workspace)?,
                message,
                &Document::Workspace,
                documents,
                &mut recorded,
            )?;
        }
        if recorded.merged.is_empty() {
            return Err(Error::NoChange);
        }
        Ok(recorded)
    }

    fn settle(
        &mut self,
        id: ActionId,
        action: Action,
        documents: &[Document],
        recorded: Recorded,
        before: Vec<(crate::Found, String)>,
    ) -> Result<Applied, Error> {
        let (mut changed, index) = self.reindex(documents, before)?;
        changed.push(crate::Changed::Reviews);
        self.record_with(action, &[], Vec::new(), index, recorded)?;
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
        loop {
            let page = self.store.history(before.as_ref(), HISTORY_BATCH)?;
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
        let mut group: Vec<Action> = Vec::new();
        self.own_newest_first(actor, |action, undone, kept, foreign| {
            let counts = kept
                && !undone.contains(&action.id)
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
        if group.is_empty() {
            return Ok(None);
        }
        self.revert_actions(actor, &group, RevertKind::Undo)
            .map(Some)
    }

    pub fn redo(&mut self, actor: &Actor) -> Result<Option<Applied>, Error> {
        let target = self.own_newest_first(actor, |action, undone, kept, _| {
            if undone.contains(&action.id) || matches!(action.operation, Operation::Keep { .. }) {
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
        })?;
        match target {
            Some(undo) => self
                .revert_actions(actor, &[undo], RevertKind::Redo)
                .map(Some),
            None => Ok(None),
        }
    }
}
