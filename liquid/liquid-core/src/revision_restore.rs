use std::collections::{HashMap, HashSet};

use automerge::{AutoCommit, ChangeHash, ObjId, ROOT, ReadDoc, Value};

use crate::app::OWNING_APP;
use crate::connection::{self, Connection};
use crate::database::Waiting;
use crate::inverse::Gone;
use crate::joined;
use crate::model::{self, Earlier};
use crate::order::Order;
use crate::revision::{HISTORY_BATCH, Parts, RowPage, SAVE_POINT_GAP_MS, Version};
use crate::row_move::{self, Landing, RowAt};
use crate::store::Store;
use crate::workspace::{Recorded, Workspace, Written};
use crate::workspace_commit::Turn;
use crate::{
    Action, ActionId, Actor, Applied, BlockId, BlockKind, Cell, ChartSource, Document, Error,
    Field, FieldId, FieldKind, FieldMove, MemoryStore, Mutation, Operation, Origin, Outside,
    PageId, Permission, Purge, RowId, chart, database, inverse, root_map, source,
};

fn all_gone(
    doc: &AutoCommit,
    view: &ObjId,
    at: &[ChangeHash],
    tables: &HashSet<String>,
) -> Option<bool> {
    let mut known = joined::tables_at(doc, view, at).peekable();
    known.peek()?;
    Some(known.all(|table| tables.contains(&table)))
}

fn lost_views(doc: &AutoCommit, at: &[ChangeHash], gone: &HashSet<String>) -> Vec<String> {
    let Ok(Some((Value::Object(_), views))) = doc.get_at(&ROOT, model::VIEWS, at) else {
        return Vec::new();
    };
    doc.map_range_at(&views, .., at)
        .filter(|item| {
            if let Some(lost) = all_gone(doc, &item.id(), at, gone) {
                return lost;
            }
            [model::TABLE, model::APP].iter().any(|key| {
                matches!(
                    doc.get_at(item.id(), *key, at),
                    Ok(Some((Value::Scalar(shown), _))) if shown.as_str().is_some_and(|shown| gone.contains(shown))
                )
            })
        })
        .map(|item| item.key.to_string())
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowVersion {
    pub text: bool,
    pub fields: bool,
}

#[derive(Clone)]
struct Step {
    after: ActionId,
    at: i64,
    started: i64,
    actor: Actor,
    begun: bool,
    there: Option<bool>,
    absent: usize,
}

struct Told {
    action: Action,
    written: bool,
    concerned: bool,
    row_there: Vec<Option<Option<bool>>>,
}

#[derive(Clone)]
pub struct VersionWalk {
    page: PageId,
    documents: Vec<Document>,
    own: Option<RowPage>,
    row: Option<RowPage>,
    places: Vec<RowAt>,
    steps: Vec<Step>,
    owned: usize,
    waiting: Vec<usize>,
    before: Option<ActionId>,
    newer: Option<(i64, Actor)>,
    ended: bool,
    #[cfg(test)]
    pub(crate) asks_always: bool,
    #[cfg(test)]
    pub(crate) asked: usize,
}

impl VersionWalk {
    pub fn ended(&self) -> bool {
        self.ended
    }

    fn waits(&self, place: usize, written: bool, concerned: bool) -> bool {
        #[cfg(test)]
        if self.asks_always {
            return true;
        }
        let steps = self.steps.len() + usize::from(self.own.is_none() || concerned);
        !written && self.waiting[place] < steps
    }

    fn take(&mut self, told: Told) {
        let Told {
            action,
            written,
            concerned,
            row_there,
        } = told;
        #[cfg(test)]
        {
            self.asked += row_there.iter().flatten().count();
        }
        if self.own.is_none() || concerned {
            self.steps.push(Step {
                started: action.started(),
                after: action.id,
                at: action.at,
                actor: action.actor,
                begun: concerned,
                there: self.places.is_empty().then_some(true),
                absent: 0,
            });
        }
        if written {
            for step in &mut self.steps[self.owned..] {
                step.there.get_or_insert(true);
            }
            self.owned = self.steps.len();
            self.waiting.fill(self.steps.len());
        }
        let places = self.places.len();
        for (waiting, there) in self.waiting.iter_mut().zip(row_there) {
            let Some(there) = there else {
                continue;
            };
            for step in &mut self.steps[*waiting..] {
                step.absent += usize::from(there == Some(false));
                if there == Some(true) || step.there.is_none() && step.absent == places {
                    step.there = there;
                }
            }
            *waiting = self.steps.len();
        }
    }

    fn grouped(&mut self) -> Vec<Version> {
        let open = self.steps.iter().position(|step| step.there.is_none());
        let known = open.filter(|_| !self.ended).unwrap_or(self.steps.len());
        let begun = self.steps[..known]
            .iter()
            .rposition(|step| step.begun && step.there == Some(true));
        let ready = begun.map_or(0, |last| last + 1);
        self.owned = self.owned.saturating_sub(ready);
        for waiting in &mut self.waiting {
            *waiting = waiting.saturating_sub(ready);
        }
        let mut versions = Vec::new();
        for step in self.steps.drain(..ready) {
            if step.there != Some(true) {
                continue;
            }
            let gap = self
                .newer
                .as_ref()
                .is_some_and(|(at, _)| at - step.at >= SAVE_POINT_GAP_MS);
            let newer = self.newer.replace((step.started, step.actor.clone()));
            if gap || newer.is_none_or(|(_, actor)| actor != step.actor) {
                versions.push(Version {
                    after: step.after,
                    at: step.at,
                    actor: step.actor,
                    save_point: gap,
                });
            }
        }
        versions
    }
}

fn shown_tables(then: &AutoCommit) -> Vec<BlockId> {
    let shown = Order::read(then);
    let mut tables = Vec::new();
    for view in shown.placed_views() {
        if view.joined.is_some() {
            tables.extend(view.tables().to_vec());
        }
        let source = chart::stored(then, &view.block).and_then(|setup| setup.source);
        if let Some(ChartSource::Table(table)) = source {
            tables.push(table);
        }
    }
    tables
}

fn heads_of(action: &Action, document: &Document) -> Option<Vec<ChangeHash>> {
    let kept = action.heads.iter().find(|(kept, _)| kept == document);
    kept.map(|(_, heads)| heads.clone()).or_else(|| {
        let mut changes = action.changes.iter();
        let (_, hash) = changes.find(|(kept, _)| kept == document)?;
        Some(vec![*hash])
    })
}

fn purges(action: &Action, page: &PageId) -> bool {
    matches!(&action.operation, Operation::Purge { target: Purge::Page(purged) } if purged == page)
}

fn cell_of(row: &database::Indexed, field: &FieldId) -> Cell {
    let held = row.cells.get(field.as_str());
    held.cloned().unwrap_or(Cell::Empty)
}

type RowThen = (BlockId, RowId, Vec<Landing>, Option<Outside>);

fn hide(doc: &mut AutoCommit, views: Vec<String>) -> Result<Vec<String>, Error> {
    let mut hidden = Vec::new();
    for view in views {
        if let Some(shown) = model::live(doc, model::VIEWS, &view) {
            model::mark_lost(doc, &shown, true)?;
            hidden.push(view);
        }
    }
    Ok(hidden)
}

impl<S: Store> Workspace<S> {
    fn gone_blocks(&mut self) -> Result<HashSet<String>, Error> {
        let workspace = self.doc(&Document::Workspace)?;
        let tables = model::placements(workspace, model::TABLES).into_iter();
        let mut gone: HashSet<String> = tables
            .filter_map(|(id, _, deleted)| deleted.then_some(id))
            .collect();
        gone.extend(model::purged(workspace, model::APPS));
        Ok(gone)
    }

    fn gone_at(&mut self, then: Option<&AutoCommit>) -> Result<HashSet<String>, Error> {
        let mut gone = self.gone_blocks()?;
        let mut shown = then.map_or_else(Vec::new, |then| Order::read(then).window(0, usize::MAX));
        shown.retain(|view| view.kind == BlockKind::App);
        for view in shown {
            for table in self.app_tables(&view.block)? {
                let workspace = self.doc(&Document::Workspace)?;
                if !model::is_purged(workspace, model::TABLES, table.as_str()) {
                    gone.remove(table.as_str());
                }
            }
        }
        Ok(gone)
    }

    fn hidden_blocks(&mut self) -> Result<Vec<(&'static str, String)>, Error> {
        let workspace = self.doc(&Document::Workspace)?;
        let apps = model::purged(workspace, model::APPS).into_iter();
        let mut hidden: Vec<_> = apps.map(|app| (model::APPS, app)).collect();
        for (table, _, deleted) in model::placements(workspace, model::TABLES) {
            let owned = model::child(workspace, &ROOT, model::TABLES)
                .and_then(|map| model::child(workspace, &map, &table))
                .is_some_and(|entry| model::string(workspace, &entry, OWNING_APP).is_some());
            if deleted && (!owned || model::is_purged(workspace, model::TABLES, &table)) {
                hidden.push((model::TABLES, table));
            }
        }
        Ok(hidden)
    }

    pub(crate) fn page_then(
        &mut self,
        page: &PageId,
        to: &Action,
    ) -> Result<Option<Earlier>, Error> {
        let shown = Document::Page(page.clone());
        let heads = self.heads_at(std::slice::from_ref(&shown), to)?.pop();
        let doc = self.doc(&shown)?;
        heads
            .filter(|(_, heads)| model::has_all(doc, heads))
            .map(|(_, heads)| model::earlier(doc, &heads))
            .transpose()
    }

    pub(crate) fn page_documents_at(
        &mut self,
        page: &PageId,
        then: Option<&AutoCommit>,
    ) -> Result<Vec<Document>, Error> {
        let mut documents = self.page_documents(page)?;
        for view in then.map_or_else(Vec::new, |then| Order::read(then).window(0, usize::MAX)) {
            for table in self.view_tables(&view)? {
                let table = Document::Table(table);
                if !documents.contains(&table) {
                    documents.push(table);
                }
            }
        }
        Ok(documents)
    }

    fn present(&mut self, action: &Action, shown: &Document) -> Result<bool, Error> {
        for (_, hash) in action.changes.iter().filter(|(on, _)| on == shown) {
            let known = match self.doc(shown) {
                Err(Error::NotFound) => false,
                doc => doc?.get_change_meta_by_hash(hash).is_some(),
            };
            if !known {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub fn versions(&mut self, page: &PageId) -> Result<Vec<Version>, Error> {
        let mut walk = self.walk_versions(page)?;
        let mut versions = Vec::new();
        while !walk.ended {
            versions.extend(self.next_versions(&mut walk, HISTORY_BATCH)?);
        }
        Ok(versions)
    }

    pub fn walk_versions(&mut self, page: &PageId) -> Result<VersionWalk, Error> {
        let (documents, own) = self.page_history(page)?;
        let places = match self.row_of(page)? {
            Some((table, row)) => self.places_of(&table, &row)?,
            None => Vec::new(),
        };
        let row = (own.is_none() && !places.is_empty()).then(|| RowPage {
            places: places.clone(),
            text: vec![Document::Page(page.clone())],
        });
        Ok(VersionWalk {
            page: page.clone(),
            documents,
            own,
            row,
            waiting: vec![0; places.len()],
            places,
            steps: Vec::new(),
            owned: 0,
            before: None,
            newer: None,
            ended: false,
            #[cfg(test)]
            asks_always: false,
            #[cfg(test)]
            asked: 0,
        })
    }

    pub fn next_versions(
        &mut self,
        walk: &mut VersionWalk,
        actions: usize,
    ) -> Result<Vec<Version>, Error> {
        if walk.ended || actions == 0 {
            return Ok(Vec::new());
        }
        let shown = Document::Page(walk.page.clone());
        let listed = self
            .store
            .history_of(&walk.documents, walk.before.as_ref(), actions)?;
        let mut next = walk.clone();
        next.ended = listed.len() < actions;
        next.before = listed.last().map(|action| action.id.clone());
        for action in listed {
            if !self.present(&action, &shown)? {
                next.ended = true;
                break;
            }
            let last = purges(&action, &walk.page);
            let told = self.told(&next, action)?;
            next.take(told);
            if last {
                next.ended = true;
                break;
            }
        }
        self.look_ahead(&mut next)?;
        let versions = next.grouped();
        *walk = next;
        Ok(versions)
    }

    fn told(&mut self, walk: &VersionWalk, action: Action) -> Result<Told, Error> {
        let written = heads_of(&action, &Document::Page(walk.page.clone())).is_some();
        let concerned = match (&walk.own, &walk.row) {
            (Some(row), _) => self.concerns_row_page(&action, row)?,
            (None, Some(row)) => written || self.concerns_row_page(&action, row)?,
            (None, None) => written,
        };
        let mut row_there = Vec::with_capacity(walk.places.len());
        for (place, (table, row)) in walk.places.iter().enumerate() {
            let document = Document::Table(table.clone());
            let heads = heads_of(&action, &document);
            row_there.push(
                match heads.filter(|_| walk.waits(place, written, concerned)) {
                    Some(heads) => Some(self.held(&document)?.and_then(|doc| {
                        model::has_all(doc, &heads)
                            .then(|| database::row_existed(doc, table, row, &heads))
                    })),
                    None => None,
                },
            );
        }
        Ok(Told {
            action,
            written,
            concerned,
            row_there,
        })
    }

    fn look_ahead(&mut self, walk: &mut VersionWalk) -> Result<(), Error> {
        if walk.ended || !walk.places.is_empty() {
            return Ok(());
        }
        let (Some(newest), Some(before)) = (walk.steps.last_mut(), &walk.before) else {
            return Ok(());
        };
        if newest.begun {
            return Ok(());
        }
        let shown = Document::Page(walk.page.clone());
        let written = self
            .store
            .newest_of(std::slice::from_ref(&shown), before)?
            .pop();
        newest.begun = match written {
            Some((_, action)) => self.present(&action, &shown)?,
            None => false,
        };
        walk.ended = !newest.begun;
        Ok(())
    }

    pub(crate) fn target(&mut self, to: &ActionId) -> Result<Action, Error> {
        let found = self.actions(std::slice::from_ref(to))?.pop();
        found
            .filter(|action| !action.changes.is_empty())
            .ok_or(Error::NotFound)
    }

    pub(crate) fn heads_at(
        &mut self,
        documents: &[Document],
        to: &Action,
    ) -> Result<Vec<(Document, Vec<ChangeHash>)>, Error> {
        let mut held = Vec::new();
        for document in documents {
            if self.held(document)?.is_some() {
                held.push(document.clone());
            }
        }
        let documents = held.as_slice();
        let mut found = HashMap::new();
        let mut missing = Vec::new();
        for document in documents {
            match heads_of(to, document) {
                Some(heads) => drop(found.insert(document.clone(), heads)),
                None => missing.push(document.clone()),
            }
        }
        for (document, action) in self.store.newest_of(&missing, &to.id)? {
            found.extend(heads_of(&action, &document).map(|heads| (document, heads)));
        }
        for document in missing {
            if let Document::Page(page) = &document
                && !found.contains_key(&document)
            {
                match self.row_then(page, to) {
                    Ok(Some(_)) if !self.was_purged(page)? => {
                        let heads = self.unwritten_row_page(page)?.doc.get_heads();
                        found.insert(document, heads);
                    }
                    Ok(_) | Err(Error::Purged) => {}
                    Err(error) => return Err(error),
                }
            }
        }
        let held = documents.iter();
        let told = held.filter_map(|document| Some((document.clone(), found.remove(document)?)));
        Ok(told.collect())
    }

    fn was_purged(&mut self, page: &PageId) -> Result<bool, Error> {
        let shown = [Document::Page(page.clone())];
        let mut before = None;
        loop {
            let listed = self
                .store
                .history_of(&shown, before.as_ref(), HISTORY_BATCH)?;
            let Some(last) = listed.last() else {
                return Ok(false);
            };
            before = Some(last.id.clone());
            if listed.iter().any(|action| purges(action, page)) {
                return Ok(true);
            }
        }
    }

    fn row_then(&mut self, page: &PageId, to: &Action) -> Result<Option<(RowAt, Earlier)>, Error> {
        let Some((table, row)) = self.row_of(page)? else {
            return Ok(None);
        };
        let mut purged = false;
        for (table, row) in self.places_of(&table, &row)? {
            let document = Document::Table(table.clone());
            let heads = self.heads_at(std::slice::from_ref(&document), to)?;
            let Some((_, heads)) = heads.into_iter().next() else {
                continue;
            };
            let doc = self.doc(&document)?;
            if !model::has_all(doc, &heads) {
                purged = true;
                continue;
            }
            let then = model::earlier(doc, &heads)?;
            match database::row_exists(&then, &table, &row) {
                Err(Error::NotFound) => {}
                found => return found.map(|()| Some(((table, row), then))),
            }
        }
        match purged {
            true => Err(Error::Purged),
            false => Ok(None),
        }
    }

    fn cells_then(
        &mut self,
        (table, row): &RowAt,
        then: &AutoCommit,
        now: &RowAt,
    ) -> Result<Vec<Landing>, Error> {
        let doc = self.table_doc(&now.0)?;
        let target = database::live(doc, &now.0)?;
        let fields = &target.fields;
        if *table == now.0 {
            let held = database::any_indexed(then, table, row, fields).ok_or(Error::NotFound)?;
            let marks = |field: &Field| held.marks.get(field.id.as_str());
            return Ok(fields
                .iter()
                .map(|field| Landing {
                    field: field.id.clone(),
                    cell: cell_of(&held, &field.id),
                    by_ai: held.by_ai(&field.id),
                    mark: marks(field).filter(|mark| !mark.open()).cloned(),
                })
                .collect());
        }
        let source = database::live(then, table)?;
        let held =
            database::any_indexed(then, table, row, &source.fields).ok_or(Error::NotFound)?;
        let doc = self.doc(&Document::Table(table.clone()))?;
        let matching = row_move::moved(doc, table, row).map_or_else(Vec::new, |moved| moved.fields);
        let mut cells = Vec::new();
        for from in &source.fields {
            let known = matching.iter().find(|(known, _)| *known == from.id);
            let (into, options) = match known.map(|(_, how)| how) {
                _ if source.title().is_some_and(|title| title.id == from.id) => {
                    (target.title(), &[][..])
                }
                Some(FieldMove::Into { field, options }) => {
                    let into = fields.iter().find(|known| known.id == *field);
                    (into, &options[..])
                }
                _ => continue,
            };
            let Some(into) = into else {
                continue;
            };
            let made = (
                from,
                &held.by_ai(&from.id)[..],
                held.marks.get(from.id.as_str()),
            );
            cells.extend(match cell_of(&held, &from.id) {
                Cell::Empty => Some(Landing::empty(&into.id)),
                Cell::Links(_) if into.kind != FieldKind::Link => None,
                cell => row_move::carried((from, &cell, &cell.text(from)), (into, options))
                    .taken
                    .map(|taken| Landing::of(made, (into, options), taken)),
            });
        }
        Ok(cells)
    }

    fn row_at(&mut self, page: &PageId, to: &ActionId) -> Result<RowThen, Error> {
        let (table, row) = self.row_of(page)?.ok_or(Error::NotFound)?;
        let target = self.target(to)?;
        let (place, then) = self.row_then(page, &target)?.ok_or(Error::NotFound)?;
        let now = self
            .table_index(&table)?
            .1
            .cells(&row)
            .cloned()
            .ok_or(Error::NotFound)?;
        let at = (table, row);
        let mut changed = Vec::new();
        for landing in self.cells_then(&place, &then, &at)? {
            let (field, before) = (&landing.field, &landing.cell);
            let held = now.get(field.as_str()).map_or(0, crate::values::count);
            if now.get(field.as_str()).unwrap_or(&Cell::Empty) == before
                || database::check_cell(self.table_doc(&at.0)?, &at.0, field, before, held).is_err()
            {
                continue;
            }
            match self.held_cell(&at.0, field, before) {
                Ok(_) => changed.push(landing),
                Err(Error::NotFound | Error::WrongKind) => {}
                Err(error) => return Err(error),
            }
        }
        let (origin, _) = database::held(&then, &place.0, &place.1)?;
        Ok((at.0, at.1, changed, origin))
    }

    pub fn row_version(&mut self, page: &PageId, to: &ActionId) -> Result<RowVersion, Error> {
        self.readable_after(std::slice::from_ref(to))?;
        let fields = match self.row_at(page, to) {
            Ok((_, _, fields, _)) => fields,
            Err(Error::NotFound | Error::Purged) => Vec::new(),
            Err(error) => return Err(error),
        };
        let mut text = false;
        let action = self.target(to)?;
        for (document, target) in self.heads_at(&[Document::Page(page.clone())], &action)? {
            let doc = self.doc(&document)?;
            let current = root_map::heads(doc);
            let mut turned = doc.diff(&current, &target);
            turned.retain(|patch| !connection::is_linking(&document, patch));
            text = !model::has_all(doc, &target) || !turned.is_empty();
        }
        Ok(RowVersion {
            text,
            fields: !fields.is_empty(),
        })
    }

    pub fn restore_fields(
        &mut self,
        actor: &Actor,
        page: &PageId,
        to: &ActionId,
    ) -> Result<Applied, Error> {
        self.permit(actor)?;
        self.readable_after(std::slice::from_ref(to))?;
        let (block, row, landings, origin) = self.row_at(page, to)?;
        if landings.is_empty() {
            return Err(Error::NoChange);
        }
        let cells = landings.iter();
        let cells = cells.map(|landing| (landing.field.clone(), landing.cell.clone()));
        let turn = Turn {
            actor: actor.clone(),
            origin: Origin::Ui,
            permission: Permission::Owner,
            approver: None,
            mutation: Mutation::SetCells {
                block: block.clone(),
                row: row.clone(),
                cells: cells.collect(),
            },
            prelude: Written::default(),
        };
        self.commit_with(turn, None, |this, _| {
            for landing in &landings {
                let (doc, index) = this.table_index(&block)?;
                let writer = (&landing.by_ai[..], landing.mark.as_ref());
                database::keep_writer(doc, index, (&block, &row, &landing.field), writer)?;
                if matches!(landing.cell, Cell::Date(_)) {
                    let entry = database::any_row(doc, &block, &row).ok_or(Error::NotFound)?;
                    crate::due::carry(doc, &entry, &landing.field, false)?;
                }
            }
            match origin.filter(|_| landings.iter().any(|it| it.cell != Cell::Empty)) {
                Some(origin) => this.mark_origin((&block, &row), &origin),
                None => Ok(()),
            }
        })
    }

    pub fn restore(
        &mut self,
        actor: &Actor,
        page: &PageId,
        to: &ActionId,
    ) -> Result<Applied, Error> {
        self.permit(actor)?;
        let restored = self.restoring(actor, page, to);
        if restored.is_err() {
            self.rollback();
        }
        restored
    }

    fn restoring(&mut self, actor: &Actor, page: &PageId, to: &ActionId) -> Result<Applied, Error> {
        self.readable_after(std::slice::from_ref(to))?;
        let action = self.target(to)?;
        let shown = Document::Page(page.clone());
        let then = self.page_then(page, &action)?;
        let documents = if self.row_of(page)?.is_some() {
            vec![shown.clone()]
        } else {
            self.page_documents_at(page, then.as_deref())?
        };
        let heads = self.heads_at(&documents, &action)?;
        if !heads.iter().any(|(document, _)| *document == shown) {
            return Err(Error::NotFound);
        }
        let mut targets = Vec::new();
        for (document, target) in heads {
            let doc = self.doc(&document)?;
            if model::has_all(doc, &target) {
                targets.push((document, target));
            } else if document == shown {
                return Err(Error::Purged);
            }
        }
        let gone = self.gone_at(then.as_deref())?;
        let shown: Vec<Document> = targets
            .iter()
            .map(|(document, _)| document.clone())
            .collect();
        let before = self.indexed(&shown, &Parts::new())?;
        let rows = self.rows_of(&shown, &Parts::new())?;
        let mut lost = self.live_connections(&shown, &Parts::new())?;
        let row_pages = self.live_row_pages(&shown)?;
        let mut touched = Vec::new();
        let mut copied = Vec::new();
        let mut recorded = Recorded::default();
        let mut hides = Vec::new();
        for (document, target) in targets {
            let doc = self.doc(&document)?;
            if root_map::heads(doc) == target {
                continue;
            }
            let hidden = match document {
                Document::Page(_) => lost_views(doc, &target, &gone),
                _ => Vec::new(),
            };
            let waiting = match &document {
                Document::Table(table) => Some((table, Waiting::of(doc, table, None)?)),
                _ => None,
            };
            let mut apart = Gone::new();
            if let Document::Table(table) = &document {
                apart.extend(row_move::moved_since(doc, table, &target)?);
            }
            let (runs, rows) = inverse::restore(doc, (&document, &apart), target)?;
            copied.extend(runs);
            recorded.edited.extend(rows);
            if let Some((table, waiting)) = waiting {
                waiting.drop_others(doc, table, None)?;
            }
            hides.extend(hide(doc, hidden)?);
            touched.push(document);
        }
        if touched.is_empty() {
            return Err(Error::NoChange);
        }
        let mut workspace_changed = false;
        let mut pages = Vec::new();
        for document in &touched {
            match document {
                Document::Page(page) => {
                    pages.push(page.clone());
                }
                Document::Table(table) => {
                    self.relink_table(table)?;
                    workspace_changed = true;
                }
                _ => {}
            }
        }
        let known = self.app_documents()?;
        for page in &pages {
            workspace_changed |= !self.register_page_apps(page)?.touched.is_empty();
        }
        let revived = self.revive_app_tables(&pages)?;
        for table in &revived {
            self.relink_table(table)?;
            touched.push(Document::Table(table.clone()));
        }
        workspace_changed |= !revived.is_empty();
        if workspace_changed {
            touched.push(Document::Workspace);
        }
        touched.extend(self.remark_row_pages(&touched.clone(), &rows, &mut Parts::new())?);
        let returned: Vec<Document> = revived.iter().cloned().map(Document::Table).collect();
        lost.extend(self.stale_views(&returned)?);
        let mut linked = shown.clone();
        linked.extend(touched.iter().filter(|kept| !shown.contains(kept)).cloned());
        let now = self.live_row_pages(&linked)?;
        let left: Vec<Document> = row_pages.difference(&now).cloned().collect();
        lost.extend(self.connections_of(&left)?);
        linked.extend(now.difference(&row_pages).cloned());
        let mut came = self.app_documents()?;
        came.retain(|app| !known.contains(app));
        came.extend(returned);
        let mut live = pages.into_iter().map(Document::Page).collect();
        let waiting = self.lost_views(&came, &mut live, &Parts::new())?;
        linked.extend(
            live.iter()
                .filter(|kept| !linked.contains(kept))
                .cloned()
                .collect::<Vec<_>>(),
        );
        touched.extend(live);
        let mut connected = self.live_connections(&linked, &Parts::new())?;
        connected.extend(waiting);
        let read_otherwise = connection::read_otherwise(&connected, &lost);
        let waiting = self.views_on(&linked)?;
        let left = waiting.left(|(_, view)| hides.contains(view));
        let kept: HashSet<&Connection> = connected.iter().collect();
        lost.retain(|connection| !kept.contains(connection));
        let (unlinked, mut linked_changes) = connection::disconnect(self, lost)?;
        let (linked, came) = connection::connect(self, connected)?;
        touched.extend(unlinked);
        touched.extend(linked);
        linked_changes.extend(came);
        linked_changes.extend(read_otherwise);
        linked_changes.extend(self.refresh_section_values(&mut touched, None)?);
        touched.sort_by_key(Document::key);
        touched.dedup();
        if !self.written(&touched) {
            return Err(Error::NoChange);
        }
        let id = ActionId::new()?;
        let action = Action {
            id: id.clone(),
            actor: actor.clone(),
            origin: Origin::Ui,
            permission: Permission::Owner,
            operation: Operation::Restore {
                page: page.clone(),
                to: to.clone(),
                copied,
            },
            changes: Vec::new(),
            heads: Vec::new(),
            at: 0,
            began: None,
            approver: None,
            quiet: false,
        };
        let mut held = shown;
        held.extend(touched.iter().cloned());
        held.sort_by_key(Document::key);
        held.dedup();
        let (mut changed, index) = self.reindex(&held, before, &Parts::new())?;
        changed.append(&mut linked_changes);
        self.record_noted(
            action,
            &touched,
            (Vec::new(), recorded),
            index,
            &mut changed,
        )?;
        self.settle_files(&mut changed);
        Ok(Applied {
            action: id,
            created: None,
            changed,
            ran: Vec::new(),
            left,
            went: Vec::new(),
        })
    }

    fn revive_app_tables(&mut self, pages: &[PageId]) -> Result<Vec<BlockId>, Error> {
        let mut apps = Vec::new();
        for page in pages {
            for view in Order::read(self.doc(&Document::Page(page.clone()))?).window(0, usize::MAX)
            {
                if view.kind == BlockKind::App {
                    apps.push(view.block);
                }
            }
        }
        let doc = self.doc(&Document::Workspace)?;
        let Some(map) = model::child(doc, &ROOT, model::TABLES) else {
            return Ok(Vec::new());
        };
        let keys: Vec<String> = doc
            .map_range(&map, ..)
            .map(|item| item.key.to_string())
            .collect();
        let mut revived = Vec::new();
        for key in keys {
            let Some(entry) = model::child(doc, &map, &key) else {
                continue;
            };
            let owner = model::string(doc, &entry, OWNING_APP);
            if model::deleted(doc, &entry)
                && !model::is_purged(doc, model::TABLES, &key)
                && owner.is_some_and(|app| apps.iter().any(|known| known.as_str() == app))
            {
                model::revive(doc, &entry)?;
                revived.push(BlockId::stored(&key));
            }
        }
        Ok(revived)
    }

    pub(crate) fn connections_of(
        &mut self,
        documents: &[Document],
    ) -> Result<Vec<Connection>, Error> {
        let mut found = Vec::new();
        for document in documents {
            match document {
                Document::Page(page) => {
                    found.extend(connection::of_page(self.doc(document)?, page));
                }
                Document::Table(table) => {
                    let doc = self.doc(document)?;
                    let fields =
                        database::read(doc, table)?.map_or_else(Vec::new, |read| read.fields);
                    found.extend(connection::of_table(table, &fields));
                }
                _ => {}
            }
        }
        Ok(found)
    }

    pub fn preview(
        &mut self,
        page: &PageId,
        to: &ActionId,
    ) -> Result<Workspace<MemoryStore>, Error> {
        let documents = self.version_documents(page, to)?;
        let mut then = Workspace::open_unsearched(MemoryStore::holding(documents))?;
        then.week_begins = self.week_begins;
        Ok(then)
    }

    pub fn version_documents(
        &mut self,
        page: &PageId,
        to: &ActionId,
    ) -> Result<Vec<(Document, Vec<u8>)>, Error> {
        let mut documents = vec![Document::Workspace];
        let mut purged = Vec::new();
        for area in self.all_areas()? {
            let area = Document::Area(area.id);
            let (gone, held) = source::split_purged(self.doc(&area)?);
            purged.extend(gone);
            documents.extend(held.into_iter().map(Document::Source));
            documents.push(area);
        }
        let action = self.target(to)?;
        let shown = self.page_then(page, &action)?;
        documents.extend(self.page_documents_at(page, shown.as_deref())?);
        if let Some((table, row)) = self.row_of(page)? {
            for (table, _) in self.places_of(&table, &row)? {
                let table = Document::Table(table);
                if self.held(&table)?.is_some() && !documents.contains(&table) {
                    documents.push(table);
                }
            }
        }
        let mut targets: HashMap<Document, Vec<ChangeHash>> =
            self.heads_at(&documents, &action)?.into_iter().collect();
        let gone = self.gone_at(shown.as_deref())?;
        let hidden = self.hidden_blocks()?;
        for table in shown.iter().flat_map(|then| shown_tables(then)) {
            let table = Document::Table(table);
            if !documents.contains(&table) {
                documents.push(table);
            }
        }
        let mut saved: Vec<(Document, Vec<u8>)> = Vec::new();
        loop {
            let mut linked = Vec::new();
            for document in documents {
                let doc = match self.doc(&document) {
                    Err(Error::NotFound) => continue,
                    doc => doc?,
                };
                let mut then = match (&document, targets.get(&document)) {
                    (_, Some(heads)) if model::has_all(doc, heads) => {
                        model::only_until(doc, heads)?
                    }
                    (Document::Page(_), _) => return Err(Error::Purged),
                    _ => doc.fork(),
                };
                match &document {
                    Document::Page(_) => {
                        let at = then.get_heads();
                        let hidden = lost_views(&then, &at, &gone);
                        hide(&mut then, hidden)?;
                    }
                    Document::Area(_) => {
                        for source in &purged {
                            model::mark_purged(&mut then, source::SOURCES, source.as_str())?;
                        }
                    }
                    Document::Workspace => {
                        for (map, id) in &hidden {
                            if let Some(entry) = model::live(&then, map, id) {
                                model::mark_deleted(&mut then, &entry)?;
                            }
                        }
                    }
                    Document::Table(table) => {
                        let targets = database::link_targets(&then, table);
                        linked.extend(targets.into_iter().flatten());
                    }
                    _ => {}
                }
                saved.push((document, then.save()));
            }
            documents = Vec::new();
            for table in linked.into_iter().map(Document::Table) {
                if !documents.contains(&table) && saved.iter().all(|(known, _)| *known != table) {
                    documents.push(table);
                }
            }
            if documents.is_empty() {
                return Ok(saved);
            }
            targets = self.heads_at(&documents, &action)?.into_iter().collect();
        }
    }
}
