use std::collections::HashSet;

use automerge::{AutoCommit, ChangeHash, PatchAction, Prop, ROOT, ReadDoc};

use crate::comment::COMMENTS;
use crate::inverse::{self, Gone};
use crate::model::{self, APPS, AREAS, BLOCKS, PAGES, TABLES};
use crate::revision_undo::left_standing;
use crate::source::SOURCES;
use crate::store::Store;
use crate::workspace::{Workspace, Written};
use crate::{
    Action, Actor, AreaId, BlockId, Cell, CommentId, Document, Error, Mutation, Operation, PageId,
    RowId, SourceId, connection, database, row_move, values,
};

#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) enum Spot {
    Document(Document),
    Row(BlockId, RowId),
    Field(BlockId, String, Option<String>),
    Value(BlockId, RowId, String, Option<String>),
    Comment(PageId, CommentId),
}

pub(crate) fn spot(document: &Document, path: &[String]) -> Option<Spot> {
    let keys: Vec<&str> = path.iter().map(String::as_str).collect();
    if let Document::Table(table) = document
        && let [BLOCKS, _, map, id, rest @ ..] = &keys[..]
    {
        let table = table.clone();
        match (*map, rest) {
            (database::ROWS, [database::CELLS, cell, ..]) => {
                let (field, id_of_value) = match cell.split_once('/') {
                    Some((field, value)) => (field, Some(value.to_owned())),
                    None => (*cell, None),
                };
                let row = RowId::stored(id);
                return Some(Spot::Value(table, row, field.to_owned(), id_of_value));
            }
            (database::ROWS, _) => return Some(Spot::Row(table, RowId::stored(id))),
            (database::FIELDS, _) => {
                let option = match rest {
                    [database::OPTIONS, option, ..] => Some((*option).to_owned()),
                    _ => None,
                };
                return Some(Spot::Field(table, (*id).to_owned(), option));
            }
            _ => {}
        }
    }
    let entry = match (document, &keys[..]) {
        (Document::Area(_), [PAGES, page, ..]) => Document::Page(PageId::stored(page)),
        (Document::Area(_), [SOURCES, source, ..]) => Document::Source(SourceId::stored(source)),
        (Document::Area(_), [model::PLACES, table, ..])
        | (Document::Workspace, [TABLES, table, ..]) => Document::Table(BlockId::stored(table)),
        (Document::Workspace, [APPS, app, ..]) => Document::App(BlockId::stored(app)),
        (Document::Workspace, [AREAS, area, ..]) => Document::Area(AreaId::stored(area)),
        (Document::Workspace | Document::Area(_), _) => return None,
        (Document::Comments(page), [COMMENTS, comment, ..]) => {
            return Some(Spot::Comment(page.clone(), CommentId::stored(comment)));
        }
        (document, _) => document.clone(),
    };
    Some(Spot::Document(entry))
}

pub(crate) fn by(action: &Action) -> &Actor {
    match (&action.approver, &action.actor) {
        (Some(approver), _) => approver,
        (None, Actor::App { caller, .. }) => caller.as_ref(),
        (None, other) => other,
    }
}

fn lived<K: AsRef<str>>(doc: &AutoCommit, path: &[K], heads: &[ChangeHash]) -> bool {
    let mut at = Some(ROOT);
    for key in path {
        at = at.and_then(|map| inverse::by_key(doc, &map, key.as_ref(), Some(heads)));
    }
    let held = |key| inverse::held(doc, at.as_ref()?, key, Some(heads));
    let hidden = held(model::DELETED) == Some(inverse::HIDDEN);
    at.is_some() && !hidden && held(model::PURGED).is_none()
}

pub(crate) fn turned<K: AsRef<str>>(
    doc: &AutoCommit,
    path: &[K],
    hash: &ChangeHash,
) -> Option<bool> {
    let change = ReadDoc::get_change_by_hash(doc, hash)?;
    let lives = lived(doc, path, &[*hash]);
    (lived(doc, path, change.deps()) != lives).then_some(lives)
}

impl<S: Store> Workspace<S> {
    pub(crate) fn check_import_undo(&mut self, action: &Action) -> Result<(), Error> {
        let Operation::Mutation(Mutation::ImportTables { tables, .. }) = &action.operation else {
            return Ok(());
        };
        for (document, heads) in &action.heads {
            let Document::Table(table) = document else {
                continue;
            };
            let fields: HashSet<_> = tables
                .iter()
                .filter(|change| change.table == *table)
                .flat_map(|change| &change.fields)
                .filter(|field| field.added)
                .map(|field| field.field.as_str())
                .collect();
            if fields.is_empty() {
                continue;
            }
            let doc = self.doc(document)?;
            let now = doc.get_heads();
            if now == *heads {
                continue;
            }
            for patch in doc.diff(heads, &now) {
                if let PatchAction::PutMap { key, .. } = &patch.action
                    && fields.contains(values::field_of(key))
                    && let Some((row, Prop::Map(map))) = patch.path.last()
                    && map == database::CELLS
                    && !model::is_undone(doc, row)
                    && inverse::held(doc, &patch.obj, key, Some(heads))
                        != inverse::held(doc, &patch.obj, key, None)
                {
                    return Err(Error::Conflict);
                }
            }
        }
        Ok(())
    }

    pub(crate) fn gone_after(
        &mut self,
        actions: &[Action],
        document: &Document,
        path: &[&str],
    ) -> Result<bool, Error> {
        let doc = self.doc(document)?;
        let changes = actions.iter().flat_map(|action| &action.changes);
        let mut changes = changes.filter(|(on, _)| on == document);
        if let Some(lives) = (changes.clone()).find_map(|(_, hash)| turned(doc, path, hash)) {
            return Ok(!lives);
        }
        let oldest = changes.next_back();
        let oldest = oldest.and_then(|(_, hash)| ReadDoc::get_change_by_hash(doc, hash));
        Ok(oldest.is_some_and(|change| !lived(doc, path, change.deps())))
    }

    pub(crate) fn table_gone_after(
        &mut self,
        actions: &[Action],
        table: &BlockId,
    ) -> Result<bool, Error> {
        let on = Document::Workspace;
        if self.gone_after(actions, &on, &[TABLES, table.as_str()])? {
            return Ok(true);
        }
        let Some((_, entry)) = self.holder_of(&Document::Table(table.clone()))? else {
            return Ok(false);
        };
        let area = model::string(self.doc(&on)?, &entry, model::AREA).unwrap_or_default();
        self.gone_after(actions, &on, &[AREAS, &area])
    }

    pub(crate) fn others_since(
        &mut self,
        actor: &Actor,
        stepped: &[Document],
        (reverted, later): (&[Action], &[Action]),
    ) -> Result<Vec<HashSet<Spot>>, Error> {
        let holds = |document: &Document| {
            matches!(
                document,
                Document::Workspace
                    | Document::Area(_)
                    | Document::Table(_)
                    | Document::Comments(_)
            )
        };
        if !stepped.iter().any(holds) || later.iter().all(|action| by(action) == actor) {
            return Ok(Vec::new());
        }
        let standing = left_standing(later);
        let mut others = Vec::new();
        for action in later {
            let goes = reverted.iter().any(|gone| gone.id == action.id);
            if goes || by(action) == actor || !standing.contains(&action.id) {
                continue;
            }
            let mut spots = HashSet::new();
            for spot in self.spots(action, stepped)? {
                if self.shows(&spot).unwrap_or(false) {
                    spots.extend(self.values(&spot)?);
                    spots.insert(spot);
                }
            }
            others.push(spots);
        }
        Ok(others)
    }

    pub(crate) fn hidden(&mut self, others: &[HashSet<Spot>]) -> Result<usize, Error> {
        let mut hidden = 0;
        for spots in others {
            for spot in spots {
                if !self.shows(spot)? {
                    hidden += 1;
                    break;
                }
            }
        }
        Ok(hidden)
    }

    fn spots(&mut self, action: &Action, stepped: &[Document]) -> Result<HashSet<Spot>, Error> {
        let mut spots = HashSet::new();
        for (document, hash) in &action.changes {
            let doc = match self.doc(document) {
                Err(Error::NotFound) => continue,
                Err(_) if !stepped.contains(document) => continue,
                doc => doc?,
            };
            let written = crate::revision_changes::written(doc, hash).unwrap_or_default();
            let own = written
                .iter()
                .filter(|(path, operation)| !connection::connects(document, path, operation));
            spots.extend(own.filter_map(|(path, _)| spot(document, path)));
        }
        for spot in spots.clone() {
            match &spot {
                Spot::Document(Document::Page(page)) => {
                    if let Some((table, row)) = self.row_of(page)? {
                        spots.remove(&spot);
                        spots.insert(Spot::Row(table, row));
                    }
                }
                Spot::Value(table, row, ..) => {
                    spots.insert(Spot::Row(table.clone(), row.clone()));
                }
                _ => {}
            }
        }
        Ok(spots)
    }

    fn values(&mut self, spot: &Spot) -> Result<Vec<Spot>, Error> {
        let Spot::Value(table, row, field, None) = spot else {
            return Ok(Vec::new());
        };
        let (_, index) = self.table_index(table)?;
        let cell = index.cells(row).and_then(|cells| cells.get(field));
        let options = cell.filter(|cell| matches!(cell, Cell::Select(_) | Cell::Options(_)));
        let options = options.map_or_else(Vec::new, values::ids).into_iter();
        let value = |id: &str| Some(id.to_owned());
        Ok(options
            .map(|id| Spot::Value(table.clone(), row.clone(), field.clone(), value(id)))
            .collect())
    }

    pub(crate) fn shows(&mut self, spot: &Spot) -> Result<bool, Error> {
        let listed = |doc: &AutoCommit, map, id: &str| model::shown(doc, map, id).is_some();
        match spot {
            Spot::Row(table, ..) | Spot::Field(table, ..) | Spot::Value(table, ..)
                if self.table_name(table)?.is_none() =>
            {
                Ok(false)
            }
            Spot::Row(table, row) | Spot::Value(table, row, ..)
                if self.table_index(table)?.1.cells(row).is_none() =>
            {
                self.lives_elsewhere(table, row)
            }
            Spot::Row(..) => Ok(true),
            Spot::Field(table, field, option) => {
                let doc = self.table_doc(table)?;
                Ok(database::shows_field(doc, table, field, option.as_deref()))
            }
            Spot::Value(table, row, field, id) => {
                let (_, index) = self.table_index(table)?;
                let cell = index.cells(row).and_then(|cells| cells.get(field));
                Ok(cell.is_some_and(|cell| {
                    let holds = |id: &String| values::ids(cell).contains(&id.as_str());
                    id.as_ref().is_none_or(holds)
                }))
            }
            Spot::Comment(page, comment) => {
                let within = Spot::Document(Document::Comments(page.clone()));
                Ok(self.shows(&within)? && self.comment(page, comment)?.is_some())
            }
            Spot::Document(Document::Page(page)) => self.page_lives(page),
            Spot::Document(Document::Comments(page)) => match self.row_of(page)? {
                Some((table, row)) => self.shows(&Spot::Row(table, row)),
                None => self.page_lives(page),
            },
            Spot::Document(Document::Source(source)) => match self.area_of_source(source) {
                Err(Error::NotFound) => Ok(false),
                found => found.map(|_| true),
            },
            Spot::Document(document) => {
                let map = match document {
                    Document::Area(_) => AREAS,
                    Document::Table(_) => TABLES,
                    Document::App(_) => APPS,
                    _ => return Ok(true),
                };
                let id = document.id().unwrap_or_default();
                Ok(listed(self.doc(&Document::Workspace)?, map, id))
            }
        }
    }

    fn lives_elsewhere(&mut self, table: &BlockId, row: &RowId) -> Result<bool, Error> {
        let doc = self.doc(&Document::Table(table.clone()))?;
        let page = crate::row_page::page_of(doc, table, row);
        let (home, now) = match row_move::moved(doc, table, row) {
            Some(moved) => moved.to,
            None => match self.row_keeping(&page, page == crate::row_page::id_of(table, row))? {
                Some(at) => at,
                None => return Ok(false),
            },
        };
        if self.table_name(&home)?.is_none() {
            return Ok(false);
        }
        Ok(self.table_index(&home)?.1.at(&now).is_some())
    }

    pub(crate) fn staying_gone(
        &mut self,
        actions: &[Action],
        documents: &[Document],
    ) -> Result<usize, Error> {
        let mut staying = 0;
        for document in documents {
            let gone: Gone = self.gone_from(document)?;
            if gone.is_empty() {
                continue;
            }
            let changes = actions.iter().flat_map(|action| &action.changes);
            let hashes: Vec<_> = changes.filter(|(on, _)| on == document).collect();
            let doc = self.doc(document)?;
            let mut returns: HashSet<&(&str, String)> = HashSet::new();
            for (_, hash) in hashes {
                let paths = crate::revision_changes::written_paths(doc, hash);
                let hid = |(map, id): &&(&str, String)| {
                    let within =
                        |path: &Vec<String>| path[..].starts_with(&[(*map).into(), id.clone()]);
                    paths.iter().any(within) && turned(doc, &[*map, id], hash) == Some(false)
                };
                returns.extend(gone.iter().filter(hid));
            }
            staying += returns.len();
        }
        Ok(staying)
    }

    pub(crate) fn leave_area(&mut self, area: &AreaId) -> Result<Written, Error> {
        let mut written = Written::default();
        for page in self.pages(area)? {
            if self.page_lives(&page.id)? {
                written.absorb(self.write_delete_page(&page.id)?);
            }
        }
        for source in self.sources(area)? {
            written.absorb(self.write_remove_source(&source.id)?);
        }
        for table in self.every_table()? {
            if table.area == *area && self.table_name(&table.id)?.is_some() {
                written.absorb(self.write_delete_table(&table.id)?);
            }
        }
        Ok(written)
    }
}
