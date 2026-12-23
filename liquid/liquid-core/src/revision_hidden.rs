use std::collections::HashSet;
use std::slice::from_ref;

use crate::inverse::Gone;
use crate::model::{self, APPS, AREAS, BLOCKS, PAGES, TABLES};
use crate::revision_undo::left_standing;
use crate::source::SOURCES;
use crate::store::Store;
use crate::workspace::{Workspace, Written};
use crate::{
    Action, Actor, AreaId, BlockId, Document, Error, PageId, RowId, SourceId, connection, database,
    row_move,
};

#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) enum Spot {
    Document(Document),
    Row(BlockId, RowId),
}

fn spot(document: &Document, path: &[String]) -> Option<Spot> {
    let keys: Vec<&str> = path.iter().map(String::as_str).collect();
    let (key, within) = keys.split_last()?;
    if connection::is_link(document, within, key) {
        return None;
    }
    let entry = match (document, &keys[..]) {
        (Document::Area(_), [PAGES, page, ..]) => Document::Page(PageId::stored(page)),
        (Document::Area(_), [SOURCES, source, ..]) => Document::Source(SourceId::stored(source)),
        (Document::Workspace, [TABLES, table, ..]) => Document::Table(BlockId::stored(table)),
        (Document::Workspace, [APPS, app, ..]) => Document::App(BlockId::stored(app)),
        (Document::Workspace, [AREAS, area, ..]) => Document::Area(AreaId::stored(area)),
        (Document::Table(table), [BLOCKS, _, database::ROWS, row, ..]) => {
            return Some(Spot::Row(table.clone(), RowId::stored(row)));
        }
        (Document::Workspace | Document::Area(_), _) => return None,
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

impl<S: Store> Workspace<S> {
    pub(crate) fn others_since(
        &mut self,
        actor: &Actor,
        stepped: &[Document],
        later: &[Action],
    ) -> Result<Vec<HashSet<Spot>>, Error> {
        let holds = |document: &Document| {
            matches!(
                document,
                Document::Workspace | Document::Area(_) | Document::Table(_)
            )
        };
        if !stepped.iter().any(holds) || later.iter().all(|action| by(action) == actor) {
            return Ok(Vec::new());
        }
        let standing = left_standing(later.iter().rev());
        let mut others = Vec::new();
        for action in later {
            if by(action) == actor || !standing.contains(&action.id) {
                continue;
            }
            let mut spots = HashSet::new();
            for spot in self.spots(action)? {
                if self.shows(&spot, true)? {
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
                if !self.shows(spot, false)? {
                    hidden += 1;
                    break;
                }
            }
        }
        Ok(hidden)
    }

    fn spots(&mut self, action: &Action) -> Result<HashSet<Spot>, Error> {
        let mut spots = HashSet::new();
        for (document, hash) in &action.changes {
            let doc = match self.doc(document) {
                Err(Error::NotFound) => continue,
                doc => doc?,
            };
            let paths = crate::revision_changes::written_paths(doc, hash);
            spots.extend(paths.iter().filter_map(|path| spot(document, path)));
        }
        let pages: Vec<Spot> = spots.iter().cloned().collect();
        for spot in pages {
            if let Spot::Document(Document::Page(page)) = &spot
                && let Some((table, row)) = self.row_of(page)?
            {
                spots.remove(&spot);
                spots.insert(Spot::Row(table, row));
            }
        }
        Ok(spots)
    }

    fn shows(&mut self, spot: &Spot, written: bool) -> Result<bool, Error> {
        let listed =
            |doc: &automerge::AutoCommit, map, id: &str| model::live(doc, map, id).is_some();
        match spot {
            Spot::Row(table, row) => {
                if self.table_name(table)?.is_none() {
                    return Ok(false);
                }
                let (_, index) = self.table_index(table)?;
                let mut found = index.named(from_ref(row)).into_iter();
                if written || found.len() > 0 {
                    return Ok(found.any(|row| row.written || !written));
                }
                self.lives_elsewhere(table, row)
            }
            Spot::Document(Document::Page(page)) => self.page_lives(page),
            Spot::Document(Document::Comments(page)) => match self.row_of(page)? {
                Some((table, row)) => self.shows(&Spot::Row(table, row), false),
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
            None => match self.row_of(&page)? {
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
            let paths: HashSet<Vec<String>> = hashes
                .into_iter()
                .flat_map(|(_, hash)| crate::revision_changes::written_paths(doc, hash))
                .collect();
            let returns = |(map, id): &&(&str, String)| {
                let within =
                    |path: &&Vec<String>| path.len() > 1 && path[0] == *map && path[1] == *id;
                let mut changed = paths.iter().filter(within).peekable();
                changed.peek().is_some() && changed.all(|path| path.len() > 2)
            };
            staying += gone.iter().filter(returns).count();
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
