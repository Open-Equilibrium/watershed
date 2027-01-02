use std::collections::{HashMap, HashSet};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, Change, ChangeHash, ObjId, ROOT};

use crate::connection::{self, Connection};
use crate::copies::{Copies, Open};
use crate::database::{Waiting, writes_marks};
use crate::inverse::{self, Gone, Taken};
use crate::inverse_cells::Undone;
use crate::inverse_staying::Others;
use crate::model::{self, APPS, AREAS, PAGES, TABLES, VIEWS};
use crate::review_work::is_agent;
use crate::revision::{Listed, Part, Parts, batch_after, holds, one_step, taking_back};
use crate::revision_hidden::{Spot, by};
use crate::revision_holds::Spots;
use crate::run_history::run_of;
use crate::section_value::Results;
use crate::source::SOURCES;
use crate::store::Store;
use crate::workspace::{Recorded, Workspace, Written};
use crate::{
    Action, ActionId, Actor, Applied, AreaId, BlockId, Changed, CopiedRun, Database, Document,
    Error, Left, Mutation, Operation, Origin, PageId, Permission, RevertKind, SourceId, Stays,
    StaysWhy, Target, ViewId, row_move,
};

#[derive(Default)]
pub(crate) struct ViewsOn {
    shown: HashSet<(PageId, String)>,
    pub(crate) waiting: HashMap<(PageId, String), &'static str>,
}

impl ViewsOn {
    pub(crate) fn left(&self, told: impl Fn(&(PageId, String)) -> bool) -> Left {
        let mut left = Left::default();
        for (_, on) in self.waiting.iter().filter(|(view, _)| told(view)) {
            *match *on {
                APPS => &mut left.app_views,
                _ => &mut left.views,
            } += 1;
        }
        left
    }
}

type Turned = Vec<(ObjId, bool)>;
type TakenIn = (Vec<Document>, Taken);
type OpenIn = (Document, Open);

pub struct Revision {
    kind: RevertKind,
    ids: Vec<ActionId>,
    pub writes: usize,
}

#[derive(Default)]
struct Past {
    restore_at: Option<crate::Trashed>,
    reassigned: Gone,
    actions: Vec<Action>,
    ended: bool,
    at: usize,
    undone: HashSet<ActionId>,
    skipped: HashSet<ActionId>,
    foreign: HashSet<Document>,
    passed: Vec<ActionId>,
    followed: usize,
    copies: HashMap<Document, Copies>,
    stands: Vec<CopiedRun>,
    others: HashMap<Document, Vec<ChangeHash>>,
    again: Vec<Action>,
    until: usize,
    several: bool,
    left: HashSet<ActionId>,
    lost: Spots,
    stood: Vec<String>,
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

    fn tell_others(&mut self, actions: &[Action], group: &[Action]) -> usize {
        let chosen = |known: &Action| actions.iter().any(|action| action.id == known.id);
        let since = self.actions.iter().rposition(chosen).unwrap_or(0);
        self.others = self.others_than(group, since);
        since
    }

    fn others_than(&self, group: &[Action], since: usize) -> HashMap<Document, Vec<ChangeHash>> {
        let mut others: HashMap<Document, Vec<ChangeHash>> = HashMap::new();
        let later = self.actions[..since].iter();
        for action in later.filter(|later| group.iter().all(|kept| !same_hand(kept, later))) {
            for (document, change) in &action.changes {
                others.entry(document.clone()).or_default().push(*change);
            }
        }
        others
    }

    fn undone_after(&self, chosen: &[Action]) -> [HashSet<ActionId>; 2] {
        let ids: Vec<ActionId> = chosen.iter().map(|action| action.id.clone()).collect();
        let reverts = || self.actions[..self.until].iter().filter_map(reverted_by);
        let ours = ids.first().map(|id| (id, &ids[..]));
        let after = undone_by(ours.into_iter().chain(reverts()));
        [undone_by(reverts()), after].map(|of| of.into_iter().cloned().collect())
    }

    fn undone(&self, document: &Document, chosen: &[Action]) -> Undone {
        let actions = &self.actions[..self.until];
        let [before, after] = self.undone_after(chosen);
        let mut undone = Undone::default();
        let on = |action: &Action| {
            let changes = action.changes.iter();
            let changes = changes.filter(|(kept, _)| kept == document);
            changes.map(|(_, hash)| *hash).collect::<Vec<_>>()
        };
        let mut merged = Vec::new();
        let mut redirected = HashMap::new();
        for action in actions.iter().rev() {
            let changes = on(action);
            let [was, is] = [&before, &after].map(|of| of.contains(&action.id));
            if let Operation::Mutation(mutation) = &action.operation
                && let Some((table, merge)) = mutation.merging()
            {
                if is && let [by] = changes.as_slice() {
                    redirected.insert(&action.id, *by);
                }
                if was != is {
                    undone.merge_edits.extend(&changes);
                }
                if !was && matches!(document, Document::Table(id) if id == table) {
                    merged.push((&action.id, &merge.other));
                }
            }
            if let Some((id, [original])) = reverted_by(action)
                && let Some(&by) = redirected.get(original)
            {
                redirected.insert(id, by);
            }
            if let Some(&by) = redirected.get(&action.id) {
                undone
                    .redirects
                    .extend(changes.iter().map(|hash| (*hash, by)));
            }
            if !matches!(document, Document::Table(_)) {
                continue;
            }
            if is {
                undone.after.extend(&changes);
            }
            if reverted_by(action).is_some() {
                undone.reverts.extend(&changes);
            } else if was != is {
                undone.turned.extend(&changes);
            }
            if was || is {
                undone.reach.extend(&changes);
            }
        }
        if undone.merge_edits.is_empty() {
            undone.redirects.clear();
        } else if !merged.is_empty() {
            let undos = Undos::of(actions);
            let by_id: HashMap<_, _> = actions.iter().map(|a| (&a.id, a)).collect();
            for (id, row) in merged {
                let latest = by_id[undos.newest(id)];
                undone
                    .merged
                    .entry(row.to_string())
                    .or_default()
                    .extend(on(latest));
            }
        }
        if !self.ended || self.until < self.actions.len() {
            undone.known = Some(actions.iter().flat_map(on).collect());
        }
        undone
    }

    fn done_with(&self, id: &ActionId) -> bool {
        self.undone.contains(id) || self.skipped.contains(id)
    }

    fn pass(&mut self) {
        self.at += 1;
        self.foreign.clear();
    }
}

pub(crate) fn reverted_by(action: &Action) -> Option<(&ActionId, &[ActionId])> {
    match &action.operation {
        Operation::Revert { reverted, .. } => Some((&action.id, reverted)),
        _ => None,
    }
}

fn same_hand(kept: &Action, later: &Action) -> bool {
    match is_agent(&kept.actor) {
        true => kept.actor == later.actor,
        false => by(kept) == by(later),
    }
}

pub(crate) fn reverters(recent: &[Action]) -> HashMap<ActionId, ActionId> {
    let mut by = HashMap::new();
    for action in recent.iter().rev() {
        if let Operation::Revert { reverted, .. } = &action.operation {
            by.extend(reverted.iter().map(|id| (id.clone(), action.id.clone())));
        }
    }
    by
}

pub(crate) fn carrier(by: &HashMap<ActionId, ActionId>, id: &ActionId) -> ActionId {
    let mut current = id;
    for _ in 0..by.len() {
        let Some(redo) = by.get(current).and_then(|undo| by.get(undo)) else {
            break;
        };
        current = redo;
    }
    current.clone()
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
        let mut seen = HashSet::new();
        let mut open = vec![id];
        while let Some(id) = open.pop() {
            if !seen.insert(id) {
                continue;
            }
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

    fn newest(&self, id: &'a ActionId) -> &'a ActionId {
        let mut newest = id;
        for _ in 0..self.reverted.len() {
            let Some(redo) = self.by.get(newest).and_then(|undo| self.by.get(undo)) else {
                break;
            };
            newest = redo;
        }
        newest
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

pub(crate) fn undone_by<'a>(
    newest_first: impl Iterator<Item = (&'a ActionId, &'a [ActionId])>,
) -> HashSet<&'a ActionId> {
    let mut undone = HashSet::new();
    for (id, reverted) in newest_first {
        if !undone.contains(id) {
            undone.extend(reverted);
        }
    }
    undone
}

pub(crate) fn left_standing(newest_first: &[Action]) -> HashSet<&ActionId> {
    let within: HashSet<&ActionId> = newest_first.iter().map(|action| &action.id).collect();
    let undone = undone_by(newest_first.iter().filter_map(reverted_by));
    let is_revert_within = |action| {
        reverted_by(action).is_some_and(|(_, ids)| ids.iter().all(|id| within.contains(id)))
    };
    let standing = newest_first
        .iter()
        .filter(|kept| !undone.contains(&kept.id));
    let standing = standing.filter(|kept| !is_revert_within(*kept));
    standing.map(|action| &action.id).collect()
}

fn revert_action(
    id: ActionId,
    actor: &Actor,
    reverted: Vec<ActionId>,
    kind: RevertKind,
    passed: Vec<ActionId>,
    copied: Vec<CopiedRun>,
) -> Action {
    Action {
        id,
        actor: actor.clone(),
        origin: Origin::Ui,
        permission: Permission::Owner,
        operation: Operation::Revert {
            reverted,
            kind,
            copied,
            passed,
            purged: false,
        },
        changes: Vec::new(),
        heads: Vec::new(),
        at: 0,
        began: None,
        approver: None,
        quiet: false,
        turn: None,
    }
}

impl<S: Store> Workspace<S> {
    pub fn revert(&mut self, actor: &Actor, ids: &[ActionId]) -> Result<Applied, Error> {
        self.permit(actor)?;
        if ids.len() > 1 {
            let mut held = Spots::new();
            loop {
                let (chosen, mut past) = self.carried(ids)?;
                past.several = true;
                let (actions, stays) = self.leaving_out(chosen, &held, &mut past)?;
                let done = self.revert_actions(actor, &actions, RevertKind::Revert, &mut past);
                match done {
                    Err(Error::Conflict) if !past.lost.is_subset(&held) => held.extend(past.lost),
                    Err(Error::NoChange)
                        if held.is_empty()
                            && stays.iter().all(|kept| kept.why != StaysWhy::AddedTo) =>
                    {
                        break;
                    }
                    Err(Error::NoChange) => return Err(Error::Conflict),
                    done => {
                        return done.map(|mut applied| {
                            applied.stays.extend(stays);
                            applied
                        });
                    }
                }
            }
        }
        let (chosen, mut past) = self.carried(ids)?;
        let actions = taking_back(chosen.iter().collect())?;
        let actions: Vec<Action> = actions.into_iter().cloned().collect();
        self.revert_actions(actor, &actions, RevertKind::Revert, &mut past)
    }

    pub(crate) fn restore_deletion(
        &mut self,
        actor: &Actor,
        entry: crate::Trashed,
    ) -> Result<Applied, Error> {
        let (mut actions, mut past) = self.carried(std::slice::from_ref(&entry.original))?;
        if entry.by_version {
            let items = || std::iter::once(&entry.item).chain(&entry.below);
            let mut own: HashSet<Document> = items().map(|item| item.target.document()).collect();
            for item in items() {
                if let crate::Purge::App(app) = &item.target {
                    own.extend(self.app_tables(app)?.into_iter().map(Document::Table));
                }
            }
            for action in &mut actions {
                action.changes.retain(|(document, _)| match document {
                    Document::Workspace | Document::Area(_) => true,
                    Document::Table(_) => own.contains(document),
                    _ => false,
                });
            }
            let doc = self.doc(&Document::Workspace)?;
            for (map, of) in [
                (APPS, Document::App as fn(BlockId) -> Document),
                (TABLES, Document::Table),
            ] {
                let ids = model::children(doc, map).into_iter().map(|(id, _)| id);
                let others = ids.filter(|id| !own.contains(&of(BlockId::stored(id))));
                past.reassigned.extend(others.map(|id| (map, id)));
            }
        }
        past.restore_at = Some(entry);
        self.revert_actions(actor, &actions, RevertKind::Revert, &mut past)
    }

    fn show_app_again(
        &mut self,
        page: &PageId,
        app: &BlockId,
        name: &str,
    ) -> Result<Written, Error> {
        let doc = self.doc(&Document::Page(page.clone()))?;
        let is_held = model::children(doc, VIEWS).iter().any(|(_, view)| {
            (!model::deleted(doc, view) || model::is_lost(doc, view))
                && model::string(doc, view, model::APP).as_deref() == Some(app.as_str())
        });
        if is_held {
            return Ok(Written::default());
        }
        self.write_add_app_view(page, None, app, name)
    }

    fn show_where_it_was(
        &mut self,
        page: &PageId,
        app: &BlockId,
        entry: &crate::Trashed,
    ) -> Result<Written, Error> {
        let views = self.views_taken(page, app, &entry.action)?;
        let shown = Document::Page(page.clone());
        let doc = self.doc(&shown)?;
        for (_, view) in &views {
            model::revive(doc, view)?;
        }
        self.reread(&shown, None)?;
        let holder = Document::App(app.clone());
        let views = views.into_iter().map(|(view, _)| Connection::View {
            holder: holder.clone(),
            page: page.clone(),
            view,
        });
        let (touched, changed) = connection::connect(self, views.collect())?;
        let mut written = Written::views(page).also(touched);
        written.changed.extend(changed);
        Ok(written)
    }

    fn rehome_app(
        &mut self,
        app: &BlockId,
        name: &str,
        entry: &crate::Trashed,
    ) -> Result<Written, Error> {
        let area = &entry.area.id;
        let doc = self.doc(&Document::Workspace)?;
        let row = model::live(doc, APPS, app.as_str()).ok_or(Error::NotFound)?;
        let old = PageId::stored(&model::string(doc, &row, model::PAGE).ok_or(Error::NotFound)?);
        if self.page_lives(&old)? && !(entry.by_version && entry.fallback) {
            return match entry.by_version {
                true => self.show_where_it_was(&old, app, entry),
                false => self.show_app_again(&old, app, name),
            };
        }
        for (view, parent) in self.app_views(app)? {
            if parent == old {
                let doc = self.app_doc(app)?;
                let row = model::live(doc, VIEWS, view.as_str()).ok_or(Error::NotFound)?;
                model::mark_deleted(doc, &row)?;
            }
        }
        let (page, doc, mut written) =
            self.new_page(area, None, None, &[(model::TITLE, name)], None)?;
        self.docs.insert(
            Document::Page(page.clone()),
            crate::workspace::Loaded::new(doc, 0),
        );
        let doc = self.doc(&Document::Area(area.clone()))?;
        let top = model::top(doc, PAGES)?;
        model::move_under(doc, &top, page.as_str(), None, crate::Place::First)?;
        written.absorb(self.write_add_app_view(&page, None, app, name)?);
        written.absorb(self.repoint_app(app, &old, &page)?);
        Ok(written)
    }

    fn leaving_out(
        &mut self,
        chosen: Vec<Action>,
        held: &Spots,
        past: &mut Past,
    ) -> Result<(Vec<Action>, Vec<Stays>), Error> {
        let (mut actions, mut stays) = (Vec::new(), Vec::new());
        let is_row = |spot: &Spot| matches!(spot, Spot::Row(..));
        let (rows, others) = held.iter().cloned().partition(is_row);
        let mut needed = vec![(StaysWhy::AddedTo, others), (StaysWhy::Moved, rows)];
        let mut known: HashMap<ActionId, Spots> = HashMap::new();
        let mut readings = HashMap::new();
        let mut refused = None;
        let mut purged = 0;
        for action in chosen {
            let is_whole = taking_back(vec![&action]) != Err(Error::Purged);
            if !is_whole || !self.kept(&action)? {
                purged += 1;
            } else if let Err(error) = self.check_import_undo(&action) {
                if error != Error::Conflict {
                    return Err(error);
                }
                refused.get_or_insert(error);
                needed.push((StaysWhy::Filled, self.needed_by(&action)?));
                stays.push(self.left_out(&action, StaysWhy::Filled)?);
                past.left.insert(action.id);
            } else if !action.changes.is_empty() {
                actions.push(action);
            }
        }
        if purged > 0 {
            stays.push(Stays {
                what: String::new(),
                why: StaysWhy::Purged,
                count: purged,
            });
        }
        let since = past.tell_others(&actions, &actions);
        needed.push((
            StaysWhy::AddedTo,
            self.moved_in(&actions, &past.actions[..since])?,
        ));
        loop {
            while let Some((why, needed_now)) = needed.pop() {
                let holders = self.with_holders(needed_now)?;
                if holders.is_empty() {
                    continue;
                }
                for action in std::mem::take(&mut actions) {
                    let made = match known.remove(&action.id) {
                        Some(made) => made,
                        None => self.made(&action, &mut readings)?,
                    };
                    if made.is_disjoint(&holders) {
                        known.insert(action.id.clone(), made);
                        actions.push(action);
                        continue;
                    }
                    refused.get_or_insert(Error::Conflict);
                    needed.push((why, made));
                    stays.push(self.left_out(&action, why)?);
                    past.left.insert(action.id);
                }
            }
            let since = past.tell_others(&actions, &actions);
            let moved = self.moved_since(&actions, &past.actions[..since])?;
            let Some((first, ..)) = moved.first() else {
                break;
            };
            refused.get_or_insert_with(|| Error::MovedSince(Box::new(first.clone())));
            let ids: HashSet<&ActionId> = moved.iter().flat_map(|(_, ids)| ids).collect();
            let (left, rest) = actions
                .into_iter()
                .partition(|action: &Action| ids.contains(&action.id));
            actions = rest;
            for action in left {
                needed.push((StaysWhy::Moved, self.needed_by(&action)?));
                stays.push(self.left_out(&action, StaysWhy::Moved)?);
                past.left.insert(action.id);
            }
        }
        match actions.is_empty() {
            true if purged > 0 => Err(refused.unwrap_or(Error::Purged)),
            true => Err(refused.unwrap_or(Error::NoChange)),
            false => Ok((actions, stays)),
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
        for document in &stepped {
            if let Document::Source(source) = document {
                self.area_holding(SOURCES, source.as_str())?;
            }
        }
        let turned = self.areas_turned(actions)?;
        stepped.retain(|document| !turned.contains(document));
        stepped.extend(turned.iter().cloned());
        let mut parts = Parts::new();
        for document in stepped.iter().filter(|kept| !turned.contains(kept)) {
            let hashes = oldest_first(actions.iter().chain(replayed), document);
            let whole = || matches!(document, Document::Table(_)).then(|| Part::Whole(None.into()));
            if let Some(part) = self.part_of(document, &hashes)?.or_else(whole) {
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
        let newest: HashSet<&ActionId> = ids.iter().map(|id| undos.newest(id)).collect();
        let again = past
            .actions
            .iter()
            .filter(|action| newest.contains(&action.id) && !carriers.contains(&action.id));
        let again = again.cloned().collect();
        let chosen = past.chosen(&carriers)?;
        past.again = again;
        Ok((chosen, past))
    }

    fn revert_actions(
        &mut self,
        actor: &Actor,
        actions: &[Action],
        kind: RevertKind,
        past: &mut Past,
    ) -> Result<Applied, Error> {
        let reverted = self.reverting(actor, actions, kind, past);
        reverted.inspect_err(|_| self.rollback())
    }

    fn reverting(
        &mut self,
        actor: &Actor,
        actions: &[Action],
        kind: RevertKind,
        past: &mut Past,
    ) -> Result<Applied, Error> {
        self.all_kept(actions)?;
        for action in actions {
            self.check_import_undo(action)?;
        }
        let replayed = match kind {
            RevertKind::Redo => {
                let Operation::Revert { reverted, .. } = &actions[0].operation else {
                    return Err(Error::Purged);
                };
                self.reach(past, reverted)?;
                let group = past.chosen(reverted)?;
                self.all_kept(&group)?;
                group
            }
            RevertKind::Undo | RevertKind::Revert => actions.to_vec(),
        };
        let affected: Vec<ActionId> = replayed.iter().map(|action| action.id.clone()).collect();
        self.readable_after(&affected)?;
        let (taken_back, since) = self.reaching_back(actions, past)?;
        let (stepped, mut parts) = self.stepped(actions, &taken_back)?;
        let before = self.indexed(&stepped, &parts)?;
        let results = self.results_on(&stepped)?;
        let rows = self.rows_of(&stepped, &parts)?;
        let shown = self.shown_by(&stepped, &parts)?;
        let held = self.live_connections(&stepped, &parts)?;
        let within = |document: &Document| {
            matches!(
                document,
                Document::Workspace | Document::Area(_) | Document::Source(_)
            )
        };
        let repositories = match stepped.iter().any(within) {
            true => Some(self.known_repositories()?.0),
            false => None,
        };
        let grants = match stepped.contains(&Document::Workspace) {
            true => Some(self.unread_grants()?),
            false => None,
        };
        let others = past.tell_others(actions, &replayed);
        self.refuse_moved_since(actions, &past.actions[..others])?;
        let nested = actions
            .iter()
            .any(|a| matches!(a.operation, Operation::Revert { .. }));
        let area = |on: &Document| matches!(on, Document::Area(_));
        let placements = nested
            && stepped.iter().any(area)
            && past.actions[..others]
                .iter()
                .flat_map(|action| &action.changes)
                .any(|(on, _)| area(on) && stepped.contains(on));
        let all = if past.several || placements {
            let all = self.everything()?;
            let rows = past
                .several
                .then(|| self.rows_on(stepped.iter().filter(|on| all.contains(on))))
                .transpose()?;
            Some((all, rows))
        } else {
            None
        };
        if !past.several && others > 0 && (stepped.contains(&Document::Workspace) || nested) {
            let arrivals = self.moved_in(actions, &past.actions[..others])?;
            let held = self.with_holders(arrivals)?;
            if !held.is_empty() && !self.made_together(actions)?.is_disjoint(&held) {
                return Err(Error::Conflict);
            }
        }
        let later = match kind {
            RevertKind::Revert => past.actions[..since].to_vec(),
            RevertKind::Undo | RevertKind::Redo => Vec::new(),
        };
        if past.restore_at.is_some() {
            let standing = left_standing(&later);
            for action in &later {
                if standing.contains(&action.id)
                    && let Operation::Mutation(
                        Mutation::SetViewTables { view, .. } | Mutation::SetViewTable { view, .. },
                    ) = &action.operation
                {
                    past.reassigned.insert((VIEWS, view.to_string()));
                }
            }
        }
        let exact_undo = kind == RevertKind::Undo && nested && others == 0;
        let others = self.others_since(actor, &stepped, (actions, &past.actions[..others]))?;
        let is_open = later
            .iter()
            .any(|later| taken_back.iter().all(|gone| gone.id != later.id));
        let stood = match kind {
            RevertKind::Revert if is_open => Some(self.as_stood(&stepped)?),
            _ => None,
        };
        let purged = self.staying_gone(actions, &stepped)?;
        let earlier = self.views_on(&stepped)?;
        let runs: Vec<&ActionId> = match kind {
            RevertKind::Redo => Vec::new(),
            _ => actions.iter().filter_map(run_of).collect(),
        };
        let ends = self.still_goes(&runs)?;
        let id = ActionId::new()?;
        let passed = past.passed.clone();
        let (touched, taken) = self.take_back(actions, past, (&stepped, ends), &parts)?;
        if !taken.changed && taken.noted.is_empty() && !ends && kind == RevertKind::Revert {
            return Err(taken.unwritten());
        }
        let mut restored = Written::default();
        let mut shown_again = None;
        if let Some(entry) = past.restore_at.take() {
            if matches!(entry.item.target, crate::Purge::App(_)) {
                for item in entry.below.iter().rev().chain([&entry.item]) {
                    if let crate::Purge::App(app) = &item.target {
                        restored.absorb(self.rehome_app(app, &item.name, &entry)?);
                    }
                }
                if let (true, crate::Purge::App(app)) = (entry.by_version, &entry.item.target) {
                    let doc = self.doc(&Document::Workspace)?;
                    let row = model::live(doc, APPS, app.as_str()).ok_or(Error::NotFound)?;
                    let page = model::string(doc, &row, model::PAGE).ok_or(Error::NotFound)?;
                    shown_again = Some(Mutation::AddAppView {
                        page: PageId::stored(&page),
                        after: None,
                        app: app.clone(),
                        title: entry.item.name,
                    });
                }
            } else if entry.fallback {
                let (map, id) = match &entry.item.target {
                    crate::Purge::Page(page) => (PAGES, page.as_str()),
                    crate::Purge::Source(source) => (SOURCES, source.as_str()),
                    crate::Purge::Table(table) => (model::PLACES, table.as_str()),
                    crate::Purge::App(_) => return Err(Error::NotFound),
                };
                let doc = self.doc(&Document::Area(entry.area.id))?;
                let top = model::top(doc, map)?;
                model::move_under(doc, &top, id, None, crate::Place::First)?;
            }
        } else if stepped.contains(&Document::Workspace) {
            for app in self.apps()? {
                let came = !shown.contains(&Document::App(app.id.clone()));
                if came && self.page_lives(&app.page)? {
                    restored.absorb(self.show_app_again(&app.page, &app.id, &app.name)?);
                }
            }
        }
        if stepped.iter().any(|doc| matches!(doc, Document::Code(_)))
            || (stepped.iter().any(area)
                && self
                    .capabilities_area()?
                    .is_some_and(|id| stepped.contains(&Document::Area(id))))
        {
            self.check_restored_names()?;
        }
        if let Some(repositories) = &repositories {
            self.refuse_repository_clash(repositories)?;
        }
        let mut written =
            self.reconnect(&stepped, (&shown, &results), held, &mut parts, exact_undo)?;
        written.absorb(restored);
        if let Some(all) = &all {
            past.lost = self.wronged(all, (actions, &past.left), (&past.actions, &stepped))?;
            if !past.lost.is_empty() {
                return Err(Error::Conflict);
            }
        }
        if let Some(grants) = &grants {
            self.refuse_unread_grants(grants)?;
        }
        written.touched.extend(touched);
        for document in &written.touched {
            let holds = matches!(document, Document::Workspace | Document::Area(_));
            if holds && !stepped.contains(document) {
                let none = Part::Entries(HashSet::new());
                parts.insert(document.clone(), none);
            }
        }
        written.touched.extend(stepped.iter().cloned());
        let marked = self.remark_row_pages(&written.touched, &rows, &mut parts)?;
        written.touched.extend(marked);
        let waiting = self.newly_waiting(&stepped, &earlier)?;
        let mut left = Left {
            hidden: self.hidden(&others)?,
            purged,
            views: waiting.views,
            app_views: waiting.app_views,
            ..taken.left
        };
        if matches!(actor, Actor::Person(_)) {
            for id in &taken.automations {
                self.restore_switch(id, &mut left)?;
            }
        }
        let stays = match kind {
            RevertKind::Revert => self.stays(&taken.kept)?,
            RevertKind::Undo | RevertKind::Redo => Vec::new(),
        };
        let stopped = self.stop_reverted(&runs, &mut written.touched)?;
        let mut action = revert_action(
            id,
            actor,
            actions.iter().map(|a| a.id.clone()).collect(),
            kind,
            passed,
            taken.copied.clone(),
        );
        if let Some(shown) = shown_again {
            action.operation = Operation::Mutation(shown);
        }
        let is_table = |on: &&Document| matches!(on, Document::Table(_));
        let is_kept = taken.changed || !taken.noted.is_empty();
        let tables = stepped.iter().filter(|on| is_kept && is_table(on));
        let recorded = Recorded {
            noted: tables.cloned().chain(taken.noted).collect(),
            edited: taken.edited,
            ..Recorded::default()
        };
        let mut applied = self.settle((action, left), recorded, written, (before, &parts))?;
        applied.changed.extend(stopped);
        applied.stays = stays;
        if let Some(stood) = stood {
            let revert = (actor, &applied.action);
            match self.went(revert, (&taken_back, &later), &taken.copied, &stood) {
                Ok((went, missed)) => (applied.went, applied.left.unnamed) = (went, missed),
                Err(_) => applied.left.unnamed = true,
            }
        }
        Ok(applied)
    }

    fn all_kept(&mut self, actions: &[Action]) -> Result<(), Error> {
        for action in actions {
            if action.changes.is_empty() || !self.kept(action)? {
                return Err(Error::Purged);
            }
        }
        Ok(())
    }

    fn areas_turned(&mut self, actions: &[Action]) -> Result<Vec<Document>, Error> {
        let changes = actions.iter().flat_map(|action| &action.changes);
        let mut turned = Vec::new();
        for (_, hash) in changes.filter(|(document, _)| *document == Document::Workspace) {
            let doc = self.doc(&Document::Workspace)?;
            for path in crate::revision_changes::written_paths(doc, hash) {
                if let [areas, area, rest @ ..] = &path[..]
                    && areas == AREAS
                    && rest.iter().all(|key| key == model::DELETED)
                {
                    turned.push(Document::Area(AreaId::stored(area)));
                }
            }
        }
        turned.sort_by_key(Document::key);
        turned.dedup();
        Ok(turned)
    }

    pub(crate) fn shown_by(
        &mut self,
        documents: &[Document],
        parts: &Parts,
    ) -> Result<HashSet<Document>, Error> {
        let mut shown = HashSet::new();
        for document in documents {
            match document {
                Document::Workspace => {
                    let tables = self.every_table()?.into_iter();
                    shown.extend(tables.map(|table| Document::Table(table.id)));
                    shown.extend(self.app_documents()?);
                    let areas = self.areas()?.into_iter();
                    shown.extend(areas.map(|area| Document::Area(area.id)));
                }
                Document::Area(area) if self.area_lives(area)? => {
                    let pages = self.pages(area)?.into_iter();
                    shown.extend(pages.map(|page| Document::Page(page.id)));
                    let sources = self.sources(area)?.into_iter();
                    shown.extend(sources.map(|source| Document::Source(source.id)));
                }
                Document::Table(table) => match parts.get(document) {
                    Some(Part::Rows { rows, .. }) => {
                        let (_, index) = self.database_index(table)?;
                        let written = index.named(rows).into_iter().filter(|row| row.written);
                        shown.extend(written.map(|row| Document::Page(row.page_in(table))));
                    }
                    _ => shown.extend(self.held_row_pages(table)?),
                },
                _ => {}
            }
        }
        Ok(shown)
    }

    fn held_row_pages(&mut self, table: &BlockId) -> Result<Vec<Document>, Error> {
        let (_, index) = self.database_index(table)?;
        let pages = index.written_pages(table);
        Ok(pages.map(Document::Page).collect())
    }

    pub(crate) fn live_row_pages(
        &mut self,
        documents: &[Document],
    ) -> Result<HashSet<Document>, Error> {
        let mut pages = HashSet::new();
        for document in documents {
            if let Document::Table(table) = document
                && self.table_name(table)?.is_some()
            {
                pages.extend(self.held_row_pages(table)?);
            }
        }
        Ok(pages)
    }

    fn moved(&mut self, moved: Vec<Document>) -> Result<Vec<Document>, Error> {
        let mut all = moved.clone();
        for document in &moved {
            if let Document::Table(table) = document {
                all.extend(self.held_row_pages(table)?);
            }
        }
        Ok(all)
    }

    pub(crate) fn stale_views(&mut self, came: &[Document]) -> Result<Vec<Connection>, Error> {
        let mut stale = Vec::new();
        for document in came {
            let Document::Table(table) = document else {
                continue;
            };
            if self.table_name(table)?.is_none() {
                continue;
            }
            for (page, view) in self.table_views(table)? {
                let shown = match self.view(&page, &view) {
                    Err(Error::NotFound) => false,
                    shown => shown?.is_some_and(|shown| shown.block == *table),
                };
                let shown = shown && self.page_lives(&page)?;
                if !shown {
                    let holder = document.clone();
                    stale.push(Connection::View { holder, page, view });
                }
            }
        }
        Ok(stale)
    }

    pub(crate) fn live_connections(
        &mut self,
        documents: &[Document],
        parts: &Parts,
    ) -> Result<Vec<Connection>, Error> {
        let mut found = Vec::new();
        let mut live = Vec::new();
        for document in documents {
            let shown = match document {
                Document::Page(page) => self.page_lives(page)?,
                Document::Table(table) => self.table_name(table)?.is_some(),
                _ => false,
            };
            match (document, parts.get(document)) {
                _ if !shown => {}
                (Document::Page(page), Some(Part::Texts(blocks))) => {
                    let doc = self.page_doc(page)?;
                    let blocks = blocks.iter();
                    found.extend(blocks.flat_map(|block| connection::of_block(doc, page, block)));
                }
                _ => live.push(document.clone()),
            }
        }
        found.extend(self.connections_of(&live)?);
        Ok(found)
    }

    pub(crate) fn gone_from(&mut self, document: &Document) -> Result<Gone, Error> {
        let maps: &[&'static str] = match document {
            Document::Area(_) => &[PAGES, SOURCES],
            Document::Workspace => &[TABLES, APPS],
            Document::Page(_) => {
                let blocks: HashSet<String> = [TABLES, APPS]
                    .into_iter()
                    .map(|map| Ok(model::purged(self.doc(&Document::Workspace)?, map)))
                    .collect::<Result<Vec<_>, Error>>()?
                    .concat()
                    .into_iter()
                    .collect();
                let views = model::showing(self.doc(document)?, &blocks);
                return Ok(views.into_iter().map(|view| (VIEWS, view)).collect());
            }
            _ => return Ok(Gone::new()),
        };
        let doc = self.doc(document)?;
        let gone = maps.iter().flat_map(|map| {
            let ids = model::purged(doc, map).into_iter();
            ids.map(|id| (*map, id)).collect::<Vec<_>>()
        });
        Ok(gone.collect())
    }

    fn users_of_purged(&mut self) -> Result<Written, Error> {
        let mut written = Written::default();
        let tables = model::purged(self.doc(&Document::Workspace)?, TABLES);
        let mut gone: Vec<Target> = tables
            .iter()
            .map(|table| Target::Table(BlockId::stored(table)))
            .collect();
        for area in self.all_areas()? {
            let Ok(doc) = self.doc(&Document::Area(area.id)) else {
                continue;
            };
            let pages = model::purged(doc, PAGES);
            gone.extend(pages.iter().map(|id| Target::Page(PageId::stored(id))));
            let sources = model::purged(doc, SOURCES);
            gone.extend(
                sources
                    .iter()
                    .map(|id| Target::Source(SourceId::stored(id))),
            );
        }
        self.grants_left(&gone, &mut written)?;
        let unnamed = Database {
            name: String::new(),
            fields: Vec::new(),
            page_template: None,
        };
        for table in &tables {
            let table = BlockId::stored(table);
            let runs = self.automations()?.into_iter().any(|automation| {
                automation.setup.tables().any(|used| *used == table)
                    && (automation.attention.is_none() || automation.owner.as_ref() == Some(&table))
            });
            if runs {
                self.table_deleted(&table, &unnamed, &mut written)?;
                written.touched.push(Document::Workspace);
            }
        }
        Ok(written)
    }

    pub(crate) fn holder_of(
        &mut self,
        document: &Document,
    ) -> Result<Option<(Document, ObjId)>, Error> {
        let (holder, map) = match document {
            Document::Page(page) => (self.area_with(page)?, PAGES),
            Document::Source(source) => (self.area_holding(SOURCES, source.as_str())?, SOURCES),
            Document::Table(_) => (None, TABLES),
            Document::Area(_) => (None, AREAS),
            Document::App(_) => (None, APPS),
            _ => return Ok(None),
        };
        let holder = match (holder, document) {
            (Some(area), _) => Document::Area(area),
            (None, Document::Page(_) | Document::Source(_)) => return Ok(None),
            (None, _) => Document::Workspace,
        };
        let doc = self.doc(&holder)?;
        let entry = document.id().and_then(|id| {
            let map = model::child(doc, &ROOT, map)?;
            model::child(doc, &map, id)
        });
        Ok(entry.map(|entry| (holder, entry)))
    }

    fn leave_all(&mut self, left: &[Document]) -> Result<Written, Error> {
        let mut written = Written::default();
        let mut hidden: Vec<(ObjId, bool)> = Vec::new();
        for document in left {
            let area = match (document, self.holder_of(document)?) {
                (Document::Area(_), _) => document.clone(),
                (_, Some((area @ Document::Area(_), _))) => area,
                _ => continue,
            };
            let Some((workspace, entry)) = self.holder_of(&area)? else {
                continue;
            };
            let doc = self.doc(&workspace)?;
            if model::deleted(doc, &entry) {
                hidden.push((entry.clone(), model::is_undone(doc, &entry)));
                model::revive(doc, &entry)?;
            }
        }
        for document in left {
            written.absorb(self.leave(document)?);
        }
        let doc = self.doc(&Document::Workspace)?;
        for (area, undone) in &hidden {
            if *undone {
                model::mark_undone(doc, area)?;
            } else {
                model::mark_deleted(doc, area)?;
            }
        }
        written
            .touched
            .extend((!hidden.is_empty()).then_some(Document::Workspace));
        Ok(written)
    }

    fn leave(&mut self, document: &Document) -> Result<Written, Error> {
        if let Document::Area(area) = document {
            return self.leave_area(area);
        }
        if let Document::App(_) = document {
            return Ok(Written::default());
        }
        let Some((holder, entry)) = self.holder_of(document)? else {
            return Ok(Written::default());
        };
        let doc = self.doc(&holder)?;
        let undone = model::is_undone(doc, &entry);
        model::revive(doc, &entry)?;
        if undone && let Document::Table(table) = document {
            for row in row_move::came_in(self.doc(document)?, table) {
                if !self.owns_arrival(table, &row)? {
                    let doc = self.doc(document)?;
                    if let Some(entry) = crate::database::any_row(doc, table, &row)
                        && !model::deleted(doc, &entry)
                    {
                        model::mark_undone(doc, &entry)?;
                        self.reread(document, None)?;
                    }
                }
            }
        }
        let written = match document {
            Document::Page(page) => self.write_delete_page(page)?,
            Document::Source(source) => self.write_remove_source(source)?,
            Document::Table(table) => self.remove_table(table, !undone)?,
            _ => Written::default(),
        };
        if undone {
            model::mark_undone(self.doc(&holder)?, &entry)?;
        }
        Ok(written)
    }

    #[cfg(any(test, feature = "test-clock"))]
    pub fn show_without_table(&mut self, page: &PageId, view: &ViewId) -> Result<(), Error> {
        let doc = self.page_doc(page)?;
        let views = model::child(doc, &ROOT, VIEWS).ok_or(Error::NotFound)?;
        let entry = model::child(doc, &views, view.as_str()).ok_or(Error::NotFound)?;
        model::mark_lost(doc, &entry, false)?;
        self.reread(&Document::Page(page.clone()), None)
    }

    pub(crate) fn views_on(&mut self, documents: &[Document]) -> Result<ViewsOn, Error> {
        let mut found = ViewsOn::default();
        for document in documents {
            let Document::Page(page) = document else {
                continue;
            };
            let doc = self.doc(document)?;
            let mut lost = Vec::new();
            for (id, view) in model::children(doc, VIEWS) {
                if !model::deleted(doc, &view) {
                    found.shown.insert((page.clone(), id));
                } else if model::is_lost(doc, &view) {
                    lost.push((id, model::holders(doc, &view)));
                }
            }
            let workspace = self.doc(&Document::Workspace)?;
            let waiting = lost.into_iter().filter_map(|(id, holders)| {
                let mut holders = holders.into_iter();
                let on = holders.find(|(map, block)| !model::is_purged(workspace, map, block))?;
                Some(((page.clone(), id), on.0))
            });
            found.waiting.extend(waiting);
        }
        Ok(found)
    }

    fn newly_waiting(&mut self, stepped: &[Document], before: &ViewsOn) -> Result<Left, Error> {
        let mut now = self.views_on(stepped)?;
        for document in stepped {
            if let Document::Page(page) = document
                && !self.page_lives(page)?
            {
                now.waiting.retain(|(on, _), _| on != page);
            }
        }
        Ok(now.left(|view| !before.shown.contains(view) && !before.waiting.contains_key(view)))
    }

    pub(crate) fn turned_views(
        &mut self,
        page: &PageId,
        keep_placeholders: bool,
    ) -> Result<(Turned, Vec<Connection>), Error> {
        let doc = self.page_doc(page)?;
        let mut views = model::children(doc, VIEWS);
        views.retain(|(_, view)| !model::deleted(doc, view) || model::is_lost(doc, view));
        let views: Vec<_> = views
            .into_iter()
            .map(|(id, view)| {
                let holders = model::holders(doc, &view);
                (id, model::deleted(doc, &view), view, holders)
            })
            .filter(|(.., holders)| !holders.is_empty())
            .collect();
        let workspace = self.doc(&Document::Workspace)?;
        let (mut lost, mut turned) = (Vec::new(), Vec::new());
        for (id, hidden, view, mut holders) in views {
            let lives =
                |(map, block): &(&str, String)| model::shown(workspace, map, block).is_some();
            let gone = !holders.iter().any(lives);
            if keep_placeholders
                && gone
                && !hidden
                && let [(TABLES, table)] = holders.as_slice()
                && let Some(entry) = model::child(workspace, &ROOT, TABLES)
                    .and_then(|map| model::child(workspace, &map, table))
                && model::deleted(workspace, &entry)
                && !model::is_undone(workspace, &entry)
                && !model::is_purged(workspace, TABLES, table)
            {
                continue;
            }
            if gone != hidden {
                turned.push((view, gone));
            }
            holders.retain(|(map, block)| gone && !model::is_purged(workspace, map, block));
            lost.extend(holders.into_iter().map(|(map, block)| {
                let block = BlockId::stored(&block);
                Connection::View {
                    holder: match map {
                        APPS => Document::App(block),
                        _ => Document::Table(block),
                    },
                    page: page.clone(),
                    view: ViewId::stored(&id),
                }
            }));
        }
        Ok((turned, lost))
    }

    fn concerned(&mut self, page: &PageId, holder: &Document) -> Result<bool, Error> {
        let (turned, lost) = match self.turned_views(page, false) {
            Err(Error::NotFound) => return Ok(false),
            found => found?,
        };
        let on =
            |lost: &Connection| matches!(lost, Connection::View { holder: on, .. } if on == holder);
        Ok(!turned.is_empty() || lost.iter().any(on))
    }

    pub(crate) fn settle_lost(
        &mut self,
        page: &PageId,
        keep_placeholders: bool,
    ) -> Result<Vec<Connection>, Error> {
        let (turned, lost) = self.turned_views(page, keep_placeholders)?;
        if !turned.is_empty() {
            let doc = self.page_doc(page)?;
            for (view, gone) in &turned {
                model::mark_lost(doc, view, *gone)?;
            }
            self.reread(&Document::Page(page.clone()), None)?;
        }
        Ok(lost)
    }

    pub(crate) fn app_documents(&mut self) -> Result<Vec<Document>, Error> {
        let apps = self.apps()?.into_iter();
        Ok(apps.map(|app| Document::App(app.id)).collect())
    }

    pub(crate) fn lost_views(
        &mut self,
        holders: &[Document],
        live: &mut Vec<Document>,
        parts: &Parts,
        exact_undo: bool,
    ) -> Result<Vec<Connection>, Error> {
        let mut lost = Vec::new();
        for document in live.iter() {
            if let Document::Page(page) = document
                && !matches!(parts.get(document), Some(Part::Texts(_)))
                && self.page_lives(page)?
            {
                lost.extend(self.settle_lost(page, exact_undo)?);
            }
        }
        for holder in holders {
            if !matches!(holder, Document::Table(_) | Document::App(_)) {
                continue;
            }
            for page in self.shown_on(holder)? {
                let document = Document::Page(page.clone());
                let is_live = live.contains(&document);
                if is_live && !matches!(parts.get(&document), Some(Part::Texts(_)))
                    || !self.concerned(&page, holder)?
                    || !self.page_lives(&page)?
                {
                    continue;
                }
                let before = self.pending_in(&document);
                lost.extend(self.settle_lost(&page, false)?);
                if !is_live && self.pending_in(&document) != before {
                    live.push(document);
                }
            }
        }
        Ok(lost)
    }

    fn reconnect(
        &mut self,
        stepped: &[Document],
        (shown, results): (&HashSet<Document>, &Results),
        held: Vec<Connection>,
        parts: &mut Parts,
        exact_undo: bool,
    ) -> Result<Written, Error> {
        for document in stepped {
            self.reread(document, parts.get(document))?;
        }
        let earlier: Vec<usize> = stepped.iter().map(|kept| self.pending_in(kept)).collect();
        let mut written = if stepped.contains(&Document::Workspace) {
            self.users_of_purged()?
        } else {
            Written::default()
        };
        let mut now = self.shown_by(stepped, parts)?;
        for document in shown {
            if let Document::Page(page) = document
                && !now.contains(document)
                && self.page_lives(page)?
            {
                now.insert(document.clone());
            }
        }
        let came = self.moved(now.difference(shown).cloned().collect())?;
        let mut left = self.moved(shown.difference(&now).cloned().collect())?;
        left.sort_by_key(|document| (matches!(document, Document::Table(_)), document.key()));
        let mut beside = Vec::new();
        for document in &left {
            let goes = match self.holder_of(document)? {
                Some((holder, entry)) if left.contains(&holder) => {
                    !model::deleted(self.doc(&holder)?, &entry)
                }
                _ => false,
            };
            if !goes {
                beside.push(document.clone());
            }
        }
        written.absorb(self.leave_all(&beside)?);
        parts.retain(|document, part| !matches!(part, Part::Texts(_)) || !came.contains(document));
        let mut live = came.clone();
        live.extend(stepped.iter().cloned());
        let apps = left.iter().filter(|left| matches!(left, Document::App(_)));
        let holders: Vec<Document> = came.iter().chain(apps).cloned().collect();
        let hidden = self.lost_views(&holders, &mut live, parts, exact_undo)?;
        let connected = self.live_connections(&live, parts)?;
        written
            .changed
            .extend(connection::read_otherwise(&connected, &held));
        let mut lost = held;
        lost.extend(self.connections_of(&left)?);
        lost.extend(self.stale_views(&came)?);
        let kept: HashSet<&Connection> = connected.iter().collect();
        lost.retain(|connection| !kept.contains(connection));
        for (touched, _) in [
            connection::disconnect(self, lost)?,
            connection::connect(self, connected)?,
            connection::connect(self, hidden)?,
        ] {
            written.touched.extend(touched);
        }
        written.touched.extend(live);
        let mut changed = Vec::new();
        for document in stepped {
            match document {
                Document::Area(area) => changed.push(Changed::Pages(area.clone())),
                Document::Workspace => changed.push(Changed::Areas),
                Document::Table(table) => changed.push(Changed::Table(table.clone())),
                Document::Page(page) => {
                    let changes = |block: &BlockId| Changed::Block(page.clone(), block.clone());
                    if let Some(Part::Texts(blocks)) = parts.get(document) {
                        changed.extend(blocks.iter().map(changes));
                    } else {
                        let part = parts.get(document);
                        let views = self.page(page)?.1.placed_views();
                        let views = views.filter(|view| holds(part, view.block.as_str()));
                        changed.extend(views.map(|view| changes(&view.block)));
                    }
                }
                _ => {}
            }
        }
        self.refresh_undone_values(&mut written.touched, &changed, results)?;
        written.touched.sort_by_key(Document::key);
        written.touched.dedup();
        for (document, before) in stepped.iter().zip(earlier) {
            let within = matches!(document, Document::Page(_) | Document::Table(_));
            if within && self.pending_in(document) != before {
                parts.remove(document);
            }
        }
        Ok(written)
    }

    fn take_back(
        &mut self,
        actions: &[Action],
        past: &mut Past,
        (documents, ends): (&[Document], bool),
        parts: &Parts,
    ) -> Result<TakenIn, Error> {
        loop {
            if documents.iter().any(|on| matches!(on, Document::Table(_))) {
                self.reach_back(past, actions)?;
            }
            past.follow();
            match self.taken_back(actions, (&*past, ends), documents, parts)? {
                Ok((touched, mut taken)) => {
                    if !ends && taken.noted.is_empty() && !self.written(&touched) {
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
                    past.until = past.actions.len();
                }
            }
        }
    }

    fn reach_back(&mut self, past: &mut Past, actions: &[Action]) -> Result<(), Error> {
        loop {
            let until = past.until;
            let ids: Vec<ActionId> = past.undone_after(actions).into_iter().flatten().collect();
            self.reach(past, &ids)?;
            let last = (past.actions.iter()).rposition(|action| ids.contains(&action.id));
            past.until = until.max(last.map_or(0, |last| last + 1));
            if past.until == until {
                return Ok(());
            }
        }
    }

    fn taken_back(
        &mut self,
        actions: &[Action],
        (past, ends): (&Past, bool),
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
        let mut all = Taken::default();
        let merging = past.actions[..past.until].iter().any(
            |action| matches!(&action.operation, Operation::Mutation(m) if m.merging().is_some()),
        );
        for document in documents {
            let mut gone = self.gone_from(document)?;
            if !matches!(document, Document::Area(_)) {
                gone.extend(past.reassigned.iter().cloned());
            }
            let only = match parts.get(document) {
                Some(Part::Rows { rows, .. }) => Some(rows.as_slice()),
                _ => None,
            };
            let index = |table| self.docs.get(document)?.databases.get(table);
            let marked = match document {
                Document::Table(table) => index(table).is_none_or(|index| index.marked),
                _ => false,
            };
            let doc = self.doc(document)?;
            let changes = loaded_changes(doc, &oldest_first(actions.iter(), document))?;
            if *document == Document::Workspace
                && changes.iter().any(Change::is_empty)
                && actions.iter().any(|a| reverted_by(a).is_some())
            {
                all.noted.push(document.clone());
            }
            if let Document::Table(table) = document {
                gone.extend(row_move::left_alone(doc, table, &changes));
            }
            let started = actions.iter().any(|action| matches!(
                (&action.operation, document),
                (Operation::Mutation(Mutation::InsertTemplate { page, .. }), Document::Page(id)) if page == id
            ));
            let others = if started {
                let heads: Vec<_> = changes.iter().map(Change::hash).collect();
                Others::of(doc.get_changes(&heads))
            } else {
                let hashes = past.others.get(document).into_iter().flatten();
                Others::of(hashes.filter_map(|hash| doc.get_change_by_hash(hash)))
            };
            let again = oldest_first(past.again.iter(), document).into_iter();
            let again: Vec<Change> = again
                .filter_map(|hash| doc.get_change_by_hash(&hash))
                .collect();
            let copies = past.copies.get(document).unwrap_or(&none);
            let waiting = match document {
                Document::Table(table) if marked || writes_marks(&changes) => {
                    Some((table, Waiting::of(doc, table, only)?))
                }
                _ => None,
            };
            let mut undone = if merging || matches!(document, Document::Table(_)) {
                past.undone(document, actions)
            } else {
                Undone::default()
            };
            if *document == Document::Workspace {
                undone.runs = actions
                    .iter()
                    .filter(|a| run_of(a) == Some(&a.id))
                    .map(|a| a.id.clone())
                    .collect();
            }
            let taken = inverse::take_back(
                doc,
                (document, &gone),
                (&changes, &again),
                (&others, copies, &undone),
                ends || past.several,
            )?;
            let taken = match taken {
                Ok(taken) => taken,
                Err(open) => return Ok(Err((document.clone(), open))),
            };
            if let Some((table, waiting)) = waiting {
                waiting.drop_others(doc, table, only)?;
            }
            all.automations.extend(taken.automations);
            all.edited.extend(taken.edited);
            all.copied.extend(taken.copied);
            all.changed |= taken.changed;
            all.noted.extend(taken.noted);
            all.roles_stay |= taken.roles_stay;
            all.lifts |= taken.lifts;
            all.left.notices.extend(taken.left.notices);
            all.left.cells += taken.left.cells;
            all.left.texts += taken.left.texts;
            all.left.blocks += taken.left.blocks;
            all.kept.extend(taken.kept);
        }
        if all.roles_stay && all.lifts {
            return Err(Error::Conflict);
        }
        all.left.notices.sort();
        all.left.notices.dedup();
        self.relink(&tables, &mut touched)?;
        Ok(Ok((touched, all)))
    }

    fn pending_in(&self, document: &Document) -> usize {
        let loaded = self.docs.get(document);
        loaded.map_or(0, |loaded| loaded.doc.pending_ops())
    }

    fn relink(&mut self, before: &[BlockId], touched: &mut Vec<Document>) -> Result<(), Error> {
        let before: HashSet<BlockId> = before.iter().cloned().collect();
        let after: HashSet<_> = self
            .every_table()?
            .into_iter()
            .map(|table| table.id)
            .collect();
        let tables: HashSet<_> = touched
            .iter()
            .filter_map(|document| match document {
                Document::Table(table) => Some(table.clone()),
                _ => None,
            })
            .collect();
        let mut turned = &before ^ &after;
        let mut copies: HashSet<_> = after.difference(&before).cloned().collect();
        if tables.len() > 1 {
            let workspace = self.doc(&Document::Workspace)?;
            copies.extend(
                tables
                    .iter()
                    .flat_map(|table| crate::link_index::linkers(workspace, table)),
            );
        }
        for copy in copies.intersection(&after) {
            let restored = !before.contains(copy);
            if !self
                .refresh_copied_links(copy, |table| restored || tables.contains(table))?
                .is_empty()
            {
                let document = Document::Table(copy.clone());
                self.reread(&document, None)?;
                touched.push(document);
                turned.insert(copy.clone());
            }
        }
        turned.extend(tables);
        for table in turned {
            self.relink_table(&table)?;
        }
        if self.written(&[Document::Workspace]) && !touched.contains(&Document::Workspace) {
            touched.push(Document::Workspace);
        }
        Ok(())
    }

    pub(crate) fn written(&self, documents: &[Document]) -> bool {
        documents.iter().any(|kept| self.pending_in(kept) > 0)
    }

    fn settle(
        &mut self,
        (action, left): (Action, Left),
        recorded: Recorded,
        written: Written,
        (before, parts): (Listed, &Parts),
    ) -> Result<Applied, Error> {
        let mut touched = written.touched;
        touched.sort_by_key(Document::key);
        touched.dedup();
        let (listed, mut index) = self.reindex(&touched, before, parts)?;
        let joined = written.changed.iter().filter_map(|changed| match changed {
            Changed::Block(page, block) => Some((page.clone(), block.clone())),
            _ => None,
        });
        let mut joined: Vec<(PageId, BlockId)> = joined.collect();
        joined.retain(|(page, _)| self.page_lives(page).is_ok());
        index.extend(self.block_entries(joined)?);
        index.extend(self.rows_left(&written.index)?);
        index.extend(written.index);
        let (mut changed, untouched): (Vec<_>, Vec<_>) =
            listed.into_iter().partition(|changed| match changed {
                Changed::Table(table) => touched.contains(&Document::Table(table.clone())),
                _ => true,
            });
        changed.extend(written.changed);
        self.refresh_shown_values(&mut touched, &mut changed, &mut index)?;
        changed.extend(untouched);
        changed.push(Changed::Reviews);
        touched.sort_by_key(Document::key);
        touched.dedup();
        let id = action.id.clone();
        self.record_noted(
            action,
            &touched,
            (Vec::new(), recorded),
            index,
            &mut changed,
        )?;
        self.settle_files(&mut changed);
        Ok(Applied {
            left,
            ..Applied::new(id, changed)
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

    fn reaching_back(
        &mut self,
        actions: &[Action],
        past: &mut Past,
    ) -> Result<(Vec<Action>, usize), Error> {
        let mut found = actions.to_vec();
        let mut at = 0;
        while let Some(action) = found.get(at) {
            if let Operation::Revert { reverted, .. } = &action.operation {
                let reverted = reverted.clone();
                self.reach(past, &reverted)?;
                let known = past.actions.iter();
                let more = known.filter(|known| {
                    reverted.contains(&known.id) && found.iter().all(|found| found.id != known.id)
                });
                let more: Vec<Action> = more.cloned().collect();
                found.extend(more);
            }
            at += 1;
        }
        let is_found = |known: &Action| found.iter().any(|action| action.id == known.id);
        let since = past.actions.iter().rposition(is_found).unwrap_or(0);
        Ok((found, since))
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
                past.undone.extend(reverted.iter().cloned());
                past.skipped.extend(passed.iter().cloned());
            }
            if action.origin == Origin::Ui && (by(action) == actor || run_of(action).is_some()) {
                return Ok(Some(action.clone()));
            }
            let documents = action.changes.iter().map(|(document, _)| document.clone());
            past.foreign.extend(documents);
            past.at += 1;
        }
    }

    pub fn choose_revision(
        &mut self,
        actor: &Actor,
        kind: RevertKind,
        ids: &[ActionId],
    ) -> Result<Revision, Error> {
        self.permit(actor)?;
        let group = match kind {
            RevertKind::Revert => self.store.actions(ids)?,
            _ => self.newest_to_revise(actor, kind, &mut Past::default())?,
        };
        let ids = match kind {
            RevertKind::Revert => ids.to_vec(),
            _ => group.iter().map(|action| action.id.clone()).collect(),
        };
        let mut writes = 0;
        for (document, hash) in group.iter().flat_map(|action| &action.changes) {
            if let Ok(Some(doc)) = self.held(document)
                && let Some(change) = doc.get_change_meta_by_hash(hash)
            {
                writes += (change.max_op.saturating_sub(change.start_op) + 1) as usize;
            }
        }
        Ok(Revision { kind, ids, writes })
    }

    pub fn revise(&mut self, actor: &Actor, chosen: &Revision) -> Result<Option<Applied>, Error> {
        let Revision { kind, ids, .. } = chosen;
        if *kind == RevertKind::Revert {
            return self.revert(actor, ids).map(Some);
        }
        self.permit(actor)?;
        self.not_held()?;
        if ids.is_empty() {
            return Ok(None);
        }
        let mut past = Past::default();
        self.reach(&mut past, ids)?;
        let mut group = past.chosen(ids)?;
        while past.actions[past.at..]
            .iter()
            .any(|action| ids.contains(&action.id))
        {
            if let Some(action) = self.next_own(actor, &mut past)?
                && matches!(&action.operation, Operation::Revert { kind, .. } if *kind == RevertKind::Revert)
                && !past.done_with(&action.id)
                && self.kept(&action) == Ok(false)
            {
                self.tell_stays(&action, &mut past)?;
            }
            past.pass();
        }
        group.retain(|action| !past.done_with(&action.id));
        loop {
            if group.is_empty() {
                group = self.newest_to_revise(actor, *kind, &mut past)?;
            }
            if group.is_empty() {
                return Ok(None);
            }
            match self.revert_actions(actor, &group, *kind, &mut past) {
                Err(error) => self.pass(error, &group, &mut past)?,
                Ok(mut applied) => {
                    applied.left.notices.extend(past.stood);
                    return Ok(Some(applied));
                }
            }
            group.clear();
        }
    }

    pub fn undo(&mut self, actor: &Actor) -> Result<Option<Applied>, Error> {
        let chosen = self.choose_revision(actor, RevertKind::Undo, &[])?;
        self.revise(actor, &chosen)
    }

    pub fn redo(&mut self, actor: &Actor) -> Result<Option<Applied>, Error> {
        let chosen = self.choose_revision(actor, RevertKind::Redo, &[])?;
        self.revise(actor, &chosen)
    }

    fn newest_to_revise(
        &mut self,
        actor: &Actor,
        kind: RevertKind,
        past: &mut Past,
    ) -> Result<Vec<Action>, Error> {
        match kind {
            RevertKind::Redo => Ok(self.newest_to_redo(actor, past)?.into_iter().collect()),
            _ => self.newest_to_undo(actor, past),
        }
    }

    fn pass(&mut self, error: Error, group: &[Action], past: &mut Past) -> Result<(), Error> {
        let ids = || group.iter().map(|action| action.id.clone());
        let refused = matches!(error, Error::Conflict | Error::MovedSince(_));
        let known = match error {
            Error::NoChange => true,
            Error::Conflict | Error::MovedSince(_) => ids().all(|id| self.told.contains(&id)),
            _ => false,
        };
        if known {
            if refused && let Some(newest) = group.first() {
                self.tell_stays(newest, past)?;
            }
            let again = self.brought_again(group, past)?;
            past.skipped.extend(again.iter().cloned());
            past.passed.extend(ids().chain(again));
            return Ok(());
        }
        if refused {
            self.told.extend(ids());
        }
        Err(error)
    }

    fn tell_stays(&mut self, action: &Action, past: &mut Past) -> Result<(), Error> {
        let Stays { what, .. } = self.left_out(action, StaysWhy::Changed)?;
        let told = format!("An earlier change went back, because this one stays: {what}.");
        past.stood.push(told);
        Ok(())
    }

    fn brought_again(&mut self, group: &[Action], past: &mut Past) -> Result<Vec<ActionId>, Error> {
        let undos = group.iter().filter_map(|action| match &action.operation {
            Operation::Revert {
                kind: RevertKind::Redo,
                reverted,
                ..
            } => Some(reverted),
            _ => None,
        });
        let undos: Vec<ActionId> = undos.flatten().cloned().collect();
        self.reach(past, &undos)?;
        let undos = past.chosen(&undos)?;
        let again = undos.into_iter().filter_map(|undo| match undo.operation {
            Operation::Revert { reverted, .. } => Some(reverted),
            _ => None,
        });
        Ok(again.flatten().collect())
    }

    fn newest_to_undo(&mut self, actor: &Actor, past: &mut Past) -> Result<Vec<Action>, Error> {
        let mut group: Vec<Action> = Vec::new();
        while let Some(action) = self.next_own(actor, past)? {
            let undoes = !past.done_with(&action.id)
                && match &action.operation {
                    Operation::Mutation(Mutation::FollowConversationTitle { .. }) => false,
                    Operation::Mutation(_)
                    | Operation::Restore { .. }
                    | Operation::App { .. }
                    | Operation::Run { .. } => true,
                    Operation::Revert { kind, .. } => {
                        *kind != RevertKind::Undo && !action.changes.is_empty()
                    }
                    _ => false,
                };
            let counts = undoes
                && match self.kept(&action) {
                    Err(_) if !group.is_empty() => false,
                    kept => kept?,
                };
            let joins = counts
                && (one_step(&group, &action)
                    || run_of(&action)
                        .is_some_and(|id| group.first().and_then(run_of) == Some(id)))
                && !matches!(&action.operation, Operation::Mutation(Mutation::AddComment { page, id: Some(id), .. })
                    if self.comment(page, id)?.is_some_and(|comment| comment.quote.is_some()))
                && !(group.iter().flat_map(|member| &member.changes))
                    .any(|(document, _)| past.foreign.contains(document));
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

    fn newest_to_redo(&mut self, actor: &Actor, past: &mut Past) -> Result<Option<Action>, Error> {
        while let Some(action) = self.next_own(actor, past)? {
            let passed =
                past.done_with(&action.id) || matches!(action.operation, Operation::Keep { .. });
            if !passed && !self.kept(&action).unwrap_or(true) {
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
