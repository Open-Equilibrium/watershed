use std::collections::HashMap;

use automerge::transaction::{CommitOptions, Transactable};
use automerge::{AutoCommit, ChangeHash, ReadDoc};

use crate::agent::{Gate, scope_of};
use crate::automation::starts_automations;
use crate::clock;
use crate::review::Reviewed;
use crate::role::Scope;
use crate::store::{Commit, Store, Write};
use crate::workspace::{Loaded, Recorded, Workspace, Written, header};
use crate::{
    Action, ActionId, Actor, Applied, BlockId, Cell, Changed, Created, Document, Error, FieldId,
    IndexWrite, Mutation, Operation, Origin, Permission, Request, RowId, Trigger,
};

pub(crate) struct Turn {
    pub(crate) actor: Actor,
    pub(crate) origin: Origin,
    pub(crate) permission: Permission,
    pub(crate) approver: Option<Actor>,
    pub(crate) mutation: Mutation,
    pub(crate) prelude: Written,
}

pub(crate) struct Stamp {
    pub(crate) id: ActionId,
    pub(crate) began: i64,
    pub(crate) at: i64,
}

pub(crate) const COMPACT_AFTER: usize = 1_000;
const COMPACT_CHANGE: usize = 10_000;
pub const MAX_PAGE_BYTES: usize = 64 * 1024 * 1024;

type Event = (Trigger, RowId);

#[derive(Default)]
pub(crate) struct Events {
    order: Vec<Event>,
    before: HashMap<Event, Cell>,
}

impl Events {
    pub(crate) fn watch<S: Store>(
        &mut self,
        w: &mut Workspace<S>,
        table: &BlockId,
        row: &RowId,
        field: &FieldId,
    ) -> Result<(), Error> {
        let event = (
            Trigger::FieldChanged(table.clone(), field.clone()),
            row.clone(),
        );
        if let std::collections::hash_map::Entry::Vacant(slot) = self.before.entry(event) {
            let value = w.database_index(table)?.1.cell(row, field);
            self.order.push(slot.key().clone());
            slot.insert(value);
        }
        Ok(())
    }

    pub(crate) fn before<S: Store>(
        &mut self,
        w: &mut Workspace<S>,
        mutation: &Mutation,
    ) -> Result<(), Error> {
        if let Mutation::ChangeTables { tables } = mutation {
            for change in tables {
                for row in change.rows.iter().filter(|row| !row.kept) {
                    if row.added {
                        self.added(&change.table, &row.row, &row.cells);
                    } else {
                        for (field, _) in &row.cells {
                            self.watch(w, &change.table, &row.row, field)?;
                        }
                    }
                }
            }
        } else {
            let mut result = Ok(());
            mutation.edited_cells(|table, row, field, _| {
                if result.is_ok() {
                    result = self.watch(w, table, row, field);
                }
            });
            result?;
        }
        Ok(())
    }

    fn added(&mut self, table: &BlockId, row: &RowId, cells: &[(FieldId, Cell)]) {
        self.order
            .push((Trigger::RowAdded(table.clone()), row.clone()));
        for (field, _) in cells {
            let event = (
                Trigger::FieldChanged(table.clone(), field.clone()),
                row.clone(),
            );
            if self.before.insert(event.clone(), Cell::Empty).is_none() {
                self.order.push(event);
            }
        }
    }

    pub(crate) fn created(&mut self, mutation: &Mutation, created: Option<&Created>) {
        match (mutation, created) {
            (
                Mutation::AddRow { block, cells, .. } | Mutation::AddViewRow { block, cells, .. },
                Some(Created::Row(row)),
            ) => self.added(block, row, cells),
            (Mutation::AddRows { block, rows }, Some(Created::Rows(made))) => {
                for (row, cells) in made.iter().zip(rows) {
                    self.added(block, row, cells);
                }
            }
            (Mutation::MoveRows { to, .. }, Some(Created::Rows(rows))) => {
                for row in rows {
                    self.added(to, row, &[]);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn finish<S: Store>(self, w: &mut Workspace<S>) -> Result<Vec<Event>, Error> {
        let mut fired = Vec::new();
        for event in self.order {
            if let (Trigger::FieldChanged(table, field), row) = &event {
                let index = w.database_index(table)?.1;
                let Some(cells) = index.cells(row) else {
                    continue;
                };
                if cells.get(field.as_str()).unwrap_or(&Cell::Empty) == &self.before[&event] {
                    continue;
                }
            }
            fired.push(event);
        }
        Ok(fired)
    }
}

fn is_large(change: &automerge::Change) -> bool {
    change.len() >= COMPACT_CHANGE
}

pub(crate) fn holds_large_change(chunk: &[u8]) -> bool {
    chunk.len() >= COMPACT_CHANGE / 10
        && automerge::Change::try_from(chunk).is_ok_and(|change| is_large(&change))
}

fn outgrows(loaded: &mut Loaded, document: &Document, cap: usize, writes: &mut Vec<Write>) -> bool {
    if !matches!(document, Document::Page(_)) || loaded.bytes <= cap {
        return false;
    }
    if loaded.chunks > 1 {
        pack(loaded, document, writes);
    }
    loaded.bytes > cap
}

fn pack(loaded: &mut Loaded, document: &Document, writes: &mut Vec<Write>) {
    let snapshot = loaded.doc.save();
    loaded.was_packed(snapshot.len());
    writes.push(Write::Replace {
        document: document.clone(),
        snapshot,
    });
}

fn append_unwritten(
    loaded: &mut Loaded,
    document: &Document,
    made: ChangeHash,
    writes: &mut Vec<Write>,
) {
    let chunk = loaded.unwritten(made);
    if chunk.is_empty() {
        return;
    }
    loaded.bytes += chunk.len();
    loaded.chunks += 1;
    writes.push(Write::Append {
        document: document.clone(),
        chunk,
    });
}

fn append(loaded: &mut Loaded, document: &Document, made: ChangeHash, writes: &mut Vec<Write>) {
    append_unwritten(loaded, document, made, writes);
    let Some(mut change) = loaded.doc.get_change_by_hash(&made) else {
        return;
    };
    loaded.grew(&change);
    let large = is_large(&change);
    let packs = match loaded.is_big() {
        true => loaded.packs_in_the_edit(),
        false => large || loaded.chunks >= COMPACT_AFTER,
    };
    if packs {
        return pack(loaded, document, writes);
    }
    let chunk = change.bytes().into_owned();
    loaded.bytes += chunk.len();
    loaded.chunks += 1;
    loaded.slow |= large;
    writes.push(Write::Append {
        document: document.clone(),
        chunk,
    });
}

impl<S: Store> Workspace<S> {
    pub fn apply(&mut self, request: Request) -> Result<Applied, Error> {
        self.insert(request, None)
    }

    pub fn insert(
        &mut self,
        mut request: Request,
        replace: Option<&crate::ViewId>,
    ) -> Result<Applied, Error> {
        let permission = self.authority(&request.actor)?;
        let owner = matches!(permission, Permission::Owner);
        let held = !owner && self.gate(&permission, &request.mutation)? == Gate::Propose;
        let mut prelude = Written::default();
        if let Some(view) = replace {
            if !owner || request.origin != Origin::Ui {
                return Err(Error::NotAllowed);
            }
            let (page, after) = match &mut request.mutation {
                Mutation::AddMediaBlock { page, after, .. }
                | Mutation::AddCalculationBlock { page, after, .. }
                | Mutation::AddChartBlock { page, after, .. }
                | Mutation::AddWhiteboardBlock { page, after, .. }
                | Mutation::AddConversationBlock { page, after, .. }
                | Mutation::AddEmbed { page, after, .. }
                | Mutation::AddAppView { page, after, .. }
                | Mutation::AddTableView { page, after, .. }
                | Mutation::AddDatabaseBlock { page, after, .. }
                | Mutation::PasteTable { page, after, .. } => (page, after),
                _ => return Err(Error::WrongKind),
            };
            let (doc, order) = self.page(page)?;
            if let Some(shown) = order.view(view)
                && shown.kind == crate::BlockKind::Section
            {
                let text = crate::model::section_object(doc, shown.block.as_str())
                    .ok_or(Error::NotFound)?;
                let lines = crate::section::paragraphs(doc, &text)?;
                if !matches!(lines.as_slice(), [line] if line.style == crate::TextStyle::Paragraph
                    && line.callout.is_none() && line.indent == 0 && line.runs.iter().all(|run| run.text.is_empty()))
                {
                    *after = Some(view.clone());
                } else if order.below(view).is_some() {
                    *after = order.above(view).map(|v| v.id.clone());
                    let (touched, changed, _) = self
                        .remove_view(page, view)
                        .inspect_err(|_| self.rollback())?;
                    prelude = Written::views(page);
                    prelude.touched.extend(touched);
                    prelude.changed.extend(changed);
                }
            }
        } else if let Some(merge) = request.mutation.merging() {
            let (gate, mut steps) = self.merge_settings(&permission, merge)?;
            if held || !owner && gate == Gate::Propose {
                steps.insert(0, crate::proposal::Staged::of(request.mutation));
                return self.propose_staged(request.actor, request.origin, permission, steps, None);
            }
            prelude = self.write_merge_settings(&steps, owner)?;
        } else if held {
            if let Mutation::SetCodeText { code, text, .. } = &request.mutation {
                self.check_code_text(code, text)?;
            }
            return self.propose(request.actor, request.origin, permission, request.mutation);
        }
        self.commit(Turn {
            actor: request.actor,
            origin: request.origin,
            permission,
            approver: None,
            mutation: request.mutation,
            prelude,
        })
    }

    pub(crate) fn admit(&mut self, mutation: &Mutation) -> Result<(), Error> {
        if let Some(page) = mutation.page() {
            self.area_of(page)?;
        }
        self.refuse_fixed(mutation)?;
        self.refuse_row_page(mutation)
    }

    pub(crate) fn commit(&mut self, turn: Turn) -> Result<Applied, Error> {
        self.commit_with(turn, None, |_, _, _| Ok(()))
    }

    pub(crate) fn commit_with(
        &mut self,
        turn: Turn,
        stamp: Option<Stamp>,
        settle: impl FnOnce(&mut Self, &mut Mutation, &mut Events) -> Result<(), Error>,
    ) -> Result<Applied, Error> {
        self.on_one_day(|w| w.commit_now(turn, stamp, settle))
    }

    fn commit_now(
        &mut self,
        turn: Turn,
        stamp: Option<Stamp>,
        settle: impl FnOnce(&mut Self, &mut Mutation, &mut Events) -> Result<(), Error>,
    ) -> Result<Applied, Error> {
        let Turn {
            actor,
            origin,
            permission,
            approver,
            mut mutation,
            prelude,
        } = turn;
        if let Err(error) = self
            .admit(&mutation)
            .and_then(|()| self.refuse_foreign_comment(&mutation, &actor))
        {
            self.rollback();
            return Err(error);
        }
        let by_person = matches!(actor, Actor::Person(_)) && approver.is_none();
        if matches!(mutation, Mutation::SetOutsideRow { .. }) && !by_person {
            self.rollback();
            return Err(Error::NotAllowed);
        }
        let ready = self.releasing(&mutation).and_then(|released| {
            let arming = self.arming(&actor, approver.as_ref(), &mutation)?;
            let stamp = match stamp {
                Some(stamp) => stamp,
                None => Stamp {
                    id: ActionId::new()?,
                    began: 0,
                    at: 0,
                },
            };
            Ok((released, arming, stamp))
        });
        let (released, arming, stamp) = ready.inspect_err(|_| self.rollback())?;
        let Stamp { id, began, at } = stamp;
        let leaving = self.leaving(&mutation);
        let mut events = Events::default();
        let written = events
            .before(self, &mutation)
            .and_then(|()| self.write_for(&mutation, by_person, Some(&actor)));
        let mut written = match written
            .and_then(|written| settle(self, &mut mutation, &mut events).map(|()| written))
        {
            Ok(written) => written,
            Err(error) => {
                self.rollback();
                return Err(error);
            }
        };
        written.absorb(prelude);
        if !written.changed.contains(&Changed::Capabilities)
            && self.touches_capabilities(&written.touched)
        {
            written.changed.push(Changed::Capabilities);
        }
        for (document, doc) in &written.new {
            self.docs
                .insert(document.clone(), Loaded::new(doc.clone(), 0));
        }
        if let Err(error) = self
            .check_named_template(&mutation, &written)
            .and_then(|()| self.mark_row_pages(&mut written))
        {
            self.rollback();
            return Err(error);
        }
        match self.refresh_section_values(&mut written.touched, Some(&written.changed)) {
            Ok(changed) => written.changed.extend(changed),
            Err(error) => {
                self.rollback();
                return Err(error);
            }
        }
        written.touched.sort_by_key(Document::key);
        written.touched.dedup();
        if let Err(error) = self
            .stamp_app(&mutation, written.created.as_ref(), &id, &actor)
            .and_then(|()| self.stamp_comment(&mutation, written.created.as_ref(), &actor))
        {
            self.rollback();
            return Err(error);
        }
        events.created(&mutation, written.created.as_ref());
        let mut fired = events.finish(self).inspect_err(|_| self.rollback())?;
        fired.extend(released);
        let unchanged = written.new.is_empty()
            && written.touched.iter().all(|document| {
                self.docs
                    .get(document)
                    .is_none_or(|loaded| loaded.doc.pending_ops() == 0)
            });
        if unchanged {
            return Err(Error::NoChange);
        }
        let index = match self.index_writes(&mutation, &written, leaving) {
            Ok(index) => index,
            Err(error) => {
                self.rollback();
                return Err(error);
            }
        };
        let starts = starts_automations(&actor) && mutation.merging().is_none();
        let quiet = self.stays_quiet(starts, &fired);
        let about = scope_of(&mutation);
        let action = Action {
            id: id.clone(),
            actor: actor.clone(),
            origin,
            permission,
            operation: Operation::Mutation(mutation.recorded()),
            changes: Vec::new(),
            heads: Vec::new(),
            at,
            began: (began < at).then_some(began),
            approver,
            quiet,
            turn: None,
        };
        if crate::review::awaits_review(&action) {
            written.changed.push(Changed::Reviews);
        }
        if let Some(arming) = arming
            && let Err(error) = self.arm(arming, written.created.as_ref())
        {
            self.rollback();
            return Err(error);
        }
        let changed = &mut written.changed;
        self.record(action, &written.touched, Vec::new(), index, changed)?;
        self.settle_files(changed);
        let ran = self.run_fired(starts, &fired, &id, changed);
        if let Some(Scope::Table(table)) = about {
            self.was_about(&table);
        }
        Ok(Applied {
            created: written.created,
            ran,
            ..Applied::new(id, written.changed)
        })
    }

    pub(crate) fn rollback(&mut self) {
        self.pending.clear();
        self.files_due.clear();
        self.docs.retain(|_, loaded| loaded.chunks > 0);
        for loaded in self.docs.values_mut() {
            if loaded.doc.rollback() > 0 {
                loaded.order = None;
                loaded.databases.clear();
            }
        }
    }

    pub(crate) fn write_unrecorded(
        &mut self,
        touched: &[Document],
        index: &[IndexWrite],
    ) -> Result<(), Error> {
        let mut writes = std::mem::take(&mut self.pending);
        if touched.is_empty() && writes.is_empty() {
            return Ok(());
        }
        debug_assert!(
            self.typing.is_none() || self.held.is_some(),
            "typing is finished before a write"
        );
        self.changes += 1;
        let time = clock::since_epoch().as_secs() as i64;
        let mut oversized = false;
        for document in touched {
            let Some(loaded) = self.docs.get_mut(document) else {
                continue;
            };
            let options = CommitOptions::default().with_time(time);
            if let Some(hash) = loaded.doc.commit_with(options) {
                append(loaded, document, hash, &mut writes);
                oversized |= outgrows(loaded, document, self.page_bytes, &mut writes);
            }
        }
        let stored = match oversized {
            true => Err(Error::TooLarge),
            false => self.store.write_indexed(&writes, index),
        };
        if stored.is_err() {
            self.docs.retain(|document, _| !touched.contains(document));
        }
        stored
    }

    pub(crate) fn record(
        &mut self,
        action: Action,
        touched: &[Document],
        new: Vec<(Document, AutoCommit)>,
        index: Vec<IndexWrite>,
        changed: &mut Vec<Changed>,
    ) -> Result<(), Error> {
        self.record_noted(action, touched, (new, Recorded::default()), index, changed)
    }

    pub(crate) fn record_noted(
        &mut self,
        action: Action,
        touched: &[Document],
        (new, recorded): (Vec<(Document, AutoCommit)>, Recorded),
        index: Vec<IndexWrite>,
        changed: &mut Vec<Changed>,
    ) -> Result<(), Error> {
        let settled = self
            .settle_ids(touched, None)
            .inspect_err(|_| self.rollback())?;
        let mut touched = touched.to_vec();
        touched.extend(settled.into_iter().take(1));
        self.record_with(action, &touched, new, index, recorded, changed)
    }

    pub(crate) fn record_with(
        &mut self,
        mut action: Action,
        touched: &[Document],
        new: Vec<(Document, AutoCommit)>,
        index: Vec<IndexWrite>,
        recorded: Recorded,
        changed: &mut Vec<Changed>,
    ) -> Result<(), Error> {
        debug_assert!(
            self.typing.is_none() || self.held.is_some(),
            "typing is finished before a write"
        );
        self.changes += 1;
        if action.at == 0 {
            action.at = clock::now_ms();
        }
        for (document, doc) in new {
            self.docs.insert(document, Loaded::new(doc, 0));
        }
        action.turn = self
            .turn_for(&action.actor)
            .inspect_err(|_| self.rollback())?;
        let beside = self
            .stamp_rows(&action, recorded.edited, touched, changed)
            .inspect_err(|_| self.rollback())?;
        let merged = recorded.merged.iter().map(|(document, ..)| document);
        let written = recorded.writes.iter().filter_map(Write::document);
        let named = touched.iter().chain(&recorded.dropped).chain(merged);
        if let Some(error) = self.refused_by_draft(&action.operation, named.clone().chain(written))
        {
            self.rollback();
            for document in named {
                self.docs.remove(document);
            }
            return Err(error);
        }
        self.release_absent_apps();
        let time = action.at / 1000;
        let mut writes = recorded.writes;
        writes.append(&mut self.pending);
        let mut oversized = false;
        let cap = self.page_bytes;
        let mut merged = Vec::new();
        for (document, hash, chunk) in recorded.merged {
            action.changes.push((document.clone(), hash));
            if let Some(loaded) = self.docs.get_mut(&document) {
                append_unwritten(loaded, &document, hash, &mut writes);
                loaded.chunks += 1;
                loaded.bytes += chunk.len();
                if let Some(change) = loaded.doc.get_change_by_hash(&hash) {
                    loaded.grew(&change);
                }
            }
            merged.push(document.clone());
            writes.push(Write::Append { document, chunk });
        }
        #[cfg(debug_assertions)]
        let returns = !matches!(action.operation, Operation::Mutation(_));
        let writer = if recorded.app_pressed {
            Some(crate::history::DateWriter::Person)
        } else {
            action.date_writer()
        };
        for document in touched {
            let Some(loaded) = self.docs.get_mut(document) else {
                continue;
            };
            let options = || {
                CommitOptions::default()
                    .with_message(header(
                        &action,
                        writer.filter(|_| matches!(document, Document::Table(_))),
                    ))
                    .with_time(time)
            };
            let is_new = loaded.chunks == 0
                && match document {
                    Document::Page(page) => !self.row_pages.contains_key(page),
                    Document::Comments(_) => false,
                    _ => true,
                };
            let hash = match loaded.doc.commit_with(options()) {
                Some(hash) => hash,
                None if is_new || recorded.noted.contains(document) => {
                    loaded.doc.empty_change(options())
                }
                None => continue,
            };
            #[cfg(debug_assertions)]
            crate::root_map::check(document, &mut loaded.doc, &hash, returns);
            action.changes.push((document.clone(), hash));
            if !action.quiet
                && writer.is_none()
                && let Document::Table(table) = document
            {
                let mut fields = std::collections::HashSet::new();
                crate::revision_changes::written_by(
                    &mut loaded.doc,
                    &hash,
                    &mut Default::default(),
                    |path, key, _| {
                        if path.get(4).is_some_and(|s| s == crate::database::CELLS)
                            && let Some(field) = key.and_then(FieldId::parse)
                        {
                            fields.insert(field);
                        }
                    },
                );
                action.quiet = fields.iter().any(|field| {
                    crate::database::field_kind(&loaded.doc, table, field)
                        == Ok(crate::FieldKind::Date)
                });
            }
            append(loaded, document, hash, &mut writes);
        }
        for document in &beside {
            if let Some(loaded) = self.docs.get_mut(document)
                && let Some(hash) = loaded
                    .doc
                    .commit_with(CommitOptions::default().with_time(time))
            {
                append(loaded, document, hash, &mut writes);
            }
        }
        for document in merged.iter().chain(touched).chain(&beside) {
            if let Some(loaded) = self.docs.get_mut(document) {
                oversized |= outgrows(loaded, document, cap, &mut writes);
            }
        }
        let mut documents: Vec<Document> = action
            .changes
            .iter()
            .map(|(document, _)| document.clone())
            .collect();
        documents.sort_by_key(Document::key);
        documents.dedup();
        for document in documents {
            if let Some(loaded) = self.docs.get_mut(&document) {
                action.heads.push((document, loaded.doc.get_heads()));
            }
        }
        changed.extend(self.linked_anew(&index).unwrap_or_default());
        let redacts = !recorded.redact.is_empty();
        let keeps_run = writes.iter().any(Write::keeps_run);
        let commit = Commit {
            action: &action,
            writes,
            index,
            redact: recorded.redact,
        };
        let stored = if oversized {
            Err(Error::TooLarge)
        } else {
            self.store.commit(&commit)
        };
        match (&stored, &mut self.commented) {
            (Ok(()), Some(commented)) => commented.write(&commit.index),
            _ => self.commented = None,
        }
        if let Err(error) = stored {
            for document in touched
                .iter()
                .chain(&recorded.dropped)
                .chain(&merged)
                .chain(&beside)
            {
                self.docs.remove(document);
            }
            return Err(error);
        }
        let local = merged.is_empty()
            && matches!(action.actor, Actor::Person(_))
            && action.origin == Origin::Ui;
        self.writers.push(if local { self.window } else { 0 });
        self.end_checks_after(&action);
        self.joined_turn(&action);
        if matches!(
            action.operation,
            Operation::Mutation(
                Mutation::RequestAgentGrant { .. } | Mutation::DenyAgentGrant { .. }
            )
        ) {
            self.last_access_decision = clock::now_ms();
        }
        if redacts {
            self.reviewed = Reviewed::default();
        } else {
            self.reviewed.recorded(&action);
        }
        if !changed.contains(&Changed::Asks)
            && (keeps_run || self.reaches_runs(&action.changes).unwrap_or(true))
        {
            changed.push(Changed::Asks);
        }
        for (document, _) in &action.changes {
            if let Document::Table(table) = document {
                self.was_about(table);
            }
        }
        Ok(())
    }
}
