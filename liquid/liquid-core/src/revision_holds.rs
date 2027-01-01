use std::collections::{HashMap, HashSet};

use automerge::{AutoCommit, ChangeHash};

use crate::database::{self, FIELDS, OPTIONS, ROWS};
use crate::model::{self, APPS, AREAS, BLOCKS, PAGES, TABLES};
use crate::revision::Parts;
use crate::revision_changes::{Reading, written_paths, written_within};
use crate::revision_hidden::{Spot, spot, turned};
use crate::revision_undo::left_standing;
use crate::row_move::{RowAt, kept};
use crate::source::SOURCES;
use crate::store::Store;
use crate::{Action, ActionId, AreaId, Document, Error, PageId, Workspace};

pub(crate) type Spots = HashSet<Spot>;
pub(crate) type RowsOn = HashMap<RowAt, Vec<RowAt>>;

fn entry_of<'a>(document: &Document, path: &'a [String]) -> Option<&'a [String]> {
    let key = |at: usize| path.get(at).map(String::as_str);
    let known: &[&str] = match document {
        Document::Workspace => &[AREAS, TABLES, APPS],
        Document::Area(_) => &[PAGES, SOURCES],
        Document::Table(_) if key(4) == Some(OPTIONS) => return path.get(..6),
        Document::Table(_) => {
            let within = [Some(ROWS), Some(FIELDS)].contains(&key(2));
            return path.get(..4).filter(|_| within);
        }
        _ => return None,
    };
    path.get(..2).filter(|_| known.contains(&&*path[0]))
}

fn hashes<'a>(actions: impl Iterator<Item = &'a Action>) -> HashSet<ChangeHash> {
    let changes = actions.flat_map(|action| &action.changes);
    changes.map(|(_, hash)| *hash).collect()
}

fn field(spot: Spot) -> Spot {
    match spot {
        Spot::Field(table, field, _) | Spot::Value(table, _, field, _) => {
            Spot::Field(table, field, None)
        }
        other => other,
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn made_by(
        &mut self,
        (document, hash): &(Document, ChangeHash),
        reading: &mut Reading,
    ) -> Result<Spots, Error> {
        let holds = matches!(
            document,
            Document::Workspace | Document::Area(_) | Document::Table(_)
        );
        let Some(doc) = self.held(document)?.filter(|_| holds) else {
            return Ok(Spots::new());
        };
        let paths = written_within(doc, hash, reading);
        let entries: HashSet<_> = (paths.iter())
            .filter_map(|path| entry_of(document, path))
            .collect();
        let made = entries
            .into_iter()
            .filter(|entry| turned(doc, entry, hash) == Some(true));
        Ok(made
            .filter_map(|entry| spot(document, entry).map(field))
            .collect())
    }

    pub(crate) fn made(
        &mut self,
        action: &Action,
        readings: &mut HashMap<Document, Reading>,
    ) -> Result<Spots, Error> {
        let mut made = Spots::new();
        for change in &action.changes {
            let reading = readings.entry(change.0.clone()).or_default();
            made.extend(self.made_by(change, reading)?);
        }
        Ok(made)
    }

    pub(crate) fn needed_by(&mut self, action: &Action) -> Result<Spots, Error> {
        let mut needed = self.made(action, &mut HashMap::new())?;
        for (document, hash) in &action.changes {
            let Document::Table(table) = document else {
                continue;
            };
            let Some(doc) = self.held(document)? else {
                continue;
            };
            let paths = written_paths(doc, hash);
            if self.table_name(table)?.is_none() {
                continue;
            }
            let index = &*self.table_index(table)?.1;
            let values = paths.iter().filter_map(|path| spot(document, path));
            let values = values
                .filter(|on| matches!(on, Spot::Value(_, row, ..) if index.at(row).is_some()));
            needed.extend(values.map(field));
        }
        Ok(needed)
    }

    pub(crate) fn moved_in(
        &mut self,
        actions: &[Action],
        later: &[Action],
    ) -> Result<Spots, Error> {
        let standing = left_standing(later);
        let mut needed = Spots::new();
        let others = |later: &&Action| {
            standing.contains(&later.id) && actions.iter().all(|action| action.id != later.id)
        };
        for action in later.iter().filter(others) {
            if matches!(action.operation, crate::Operation::Purged { .. }) {
                for made in self.made(action, &mut HashMap::new())? {
                    if let Spot::Row(table, row) = &made
                        && self.table_name(table)?.is_some()
                        && self
                            .table_index(table)?
                            .1
                            .at(row)
                            .is_some_and(|r| r.kept.is_some())
                    {
                        needed.insert(made);
                    }
                }
                continue;
            }
            let changes = action.changes.iter();
            let tables = changes.filter(|(document, _)| matches!(document, Document::Table(_)));
            if tables.count() < 2 {
                continue;
            }
            for landing in self.landings(action)? {
                let (table, row) = &landing.stands;
                if self.living(table, row)? == landing.stands
                    && (self.table_name(table)?.is_none()
                        || self.table_index(table)?.1.at(row).is_some())
                {
                    needed.extend(self.needed_by(action)?);
                    break;
                }
            }
        }
        Ok(needed)
    }

    pub(crate) fn with_holders(&mut self, spots: Spots) -> Result<Spots, Error> {
        let mut open: Vec<Spot> = spots.into_iter().collect();
        let mut all = Spots::new();
        while let Some(spot) = open.pop() {
            if !all.insert(spot.clone()) {
                continue;
            }
            let (area, parents) = match spot {
                Spot::Row(table, _) | Spot::Field(table, ..) | Spot::Value(table, ..) => {
                    open.push(Spot::Document(Document::Table(table)));
                    continue;
                }
                Spot::Document(Document::Table(table)) => match self.live_table_area(&table) {
                    Ok(area) => {
                        let parent = self.parent_in(&table, &area)?;
                        (Some(area), Vec::from_iter(parent))
                    }
                    Err(Error::NotFound) => continue,
                    Err(error) => return Err(error),
                },
                Spot::Document(Document::Page(page)) => {
                    if let Some((table, row)) = self.row_of(&page)? {
                        open.push(Spot::Row(table, row));
                        continue;
                    }
                    self.placed_in(PAGES, page.as_str())?
                }
                Spot::Document(Document::Source(source)) => {
                    self.placed_in(SOURCES, source.as_str())?
                }
                Spot::Document(Document::App(app)) => {
                    let views = self.app_views(&app)?.into_iter();
                    (None, views.map(|(_, page)| page).collect())
                }
                _ => continue,
            };
            let parents = parents.into_iter().map(Document::Page);
            let holders = parents.chain(area.map(Document::Area));
            open.extend(holders.map(Spot::Document));
        }
        Ok(all)
    }

    fn placed_in(&mut self, map: &str, id: &str) -> Result<(Option<AreaId>, Vec<PageId>), Error> {
        let Some(area) = self.area_holding(map, id)? else {
            return Ok((None, Vec::new()));
        };
        let doc = self.doc(&Document::Area(area.clone()))?;
        let entry = model::live(doc, map, id);
        let parent = entry.and_then(|entry| model::string(doc, &entry, model::PARENT));
        let parent = parent.map(|parent| PageId::stored(&parent));
        Ok((Some(area), Vec::from_iter(parent)))
    }

    pub(crate) fn everything(&mut self) -> Result<HashSet<Document>, Error> {
        let mut holders = vec![Document::Workspace];
        for area in self.all_areas()? {
            let area = Document::Area(area.id);
            if self.doc(&area).is_ok() {
                holders.push(area);
            }
        }
        self.shown_by(&holders, &Parts::new())
    }

    pub(crate) fn rows_on<'a>(
        &mut self,
        documents: impl Iterator<Item = &'a Document>,
    ) -> Result<RowsOn, Error> {
        let mut rows = RowsOn::new();
        for document in documents {
            let Document::Table(table) = document else {
                continue;
            };
            for row in &self.database_index(table)?.1.rows {
                let at = (table.clone(), row.id.clone());
                let trail = row.kept.as_ref().map(|kept| kept.from.clone());
                rows.insert(at, trail.unwrap_or_default());
            }
        }
        Ok(rows)
    }

    fn born<'a>(
        &mut self,
        places: impl Iterator<Item = &'a RowAt>,
    ) -> Result<Vec<Option<ChangeHash>>, Error> {
        let mut born = Vec::new();
        for (table, row) in places {
            let doc = self.held(&Document::Table(table.clone()))?;
            let of = |doc: &AutoCommit| doc.hash_for_opid(&database::any_row(doc, table, row)?);
            born.push(doc.and_then(|doc| of(doc)));
        }
        Ok(born)
    }

    pub(crate) fn made_together(&mut self, actions: &[Action]) -> Result<Spots, Error> {
        let (mut made, mut readings) = (Spots::new(), HashMap::new());
        for action in actions {
            made.extend(self.made(action, &mut readings)?);
        }
        Ok(made)
    }

    pub(crate) fn wronged(
        &mut self,
        (before, rows): &(HashSet<Document>, Option<RowsOn>),
        (actions, left): (&[Action], &HashSet<ActionId>),
        (known, stepped): (&[Action], &[Document]),
    ) -> Result<Spots, Error> {
        let now = self.everything()?;
        let chosen = |known: &Action| actions.iter().any(|action| action.id == known.id);
        let since = known.iter().rposition(chosen).map_or(0, |at| at + 1);
        let since = known[..since].iter();
        let since = since.filter(|action| !left.contains(&action.id));
        let (since, own) = (hashes(since), hashes(actions.iter()));
        let mut wronged = Spots::new();
        for document in before.difference(&now) {
            let born = match self.holder_of(document)? {
                Some((holder, entry)) => self.doc(&holder)?.hash_for_opid(&entry),
                None => None,
            };
            if born.is_none_or(|born| !since.contains(&born)) {
                wronged.insert(Spot::Document(document.clone()));
            }
        }
        let Some(rows) = rows else {
            if !wronged.is_empty() {
                let made = self.made_together(actions)?;
                wronged.retain(|spot| !made.contains(spot));
            }
            return Ok(wronged);
        };
        let gone = before.difference(&now).filter(|on| !stepped.contains(on));
        let hidden = self.rows_on(gone)?;
        let stand = self.rows_on(stepped.iter().filter(|on| now.contains(on)))?;
        let mut lost = Vec::new();
        let mut came = HashSet::new();
        for (at, trail) in rows.iter().chain(&hidden) {
            if stand.contains_key(at) {
                continue;
            }
            came.extend(trail);
            if !trail.iter().any(|place| stand.contains_key(place)) {
                let born = self.born(trail.iter().chain([at]))?;
                let within = |known: &HashSet<ChangeHash>| {
                    (born.iter()).all(|born| born.is_some_and(|born| known.contains(&born)))
                };
                if !within(&own) {
                    lost.push((at, !trail.is_empty(), !within(&since)));
                }
            }
        }
        let back = stand.keys().filter(|at| !rows.contains_key(at));
        let back: HashSet<&RowAt> = back.filter(|at| !came.contains(at)).collect();
        if wronged.is_empty() && lost.is_empty() && back.is_empty() {
            return Ok(wronged);
        }
        let made = self.made_together(actions)?;
        wronged.retain(|spot| !made.contains(spot));
        for ((table, row), moved, older) in lost {
            let spot = Spot::Row(table.clone(), row.clone());
            let goes = if made.contains(&spot) { moved } else { older };
            if goes {
                wronged.insert(spot);
            }
        }
        for spot in &made {
            let Spot::Row(table, row) = spot else {
                continue;
            };
            let on = Document::Table(table.clone());
            let Some(doc) = self.held(&on)?.filter(|_| before.contains(&on)) else {
                continue;
            };
            let trail = kept(doc, table, row).map_or_else(Vec::new, |kept| kept.from);
            if rows.contains_key(&(table.clone(), row.clone()))
                || !trail.iter().any(|place| back.contains(place))
            {
                continue;
            }
            let path = [BLOCKS, table.as_str(), ROWS, row.as_str()];
            let mut changes = actions.iter().flat_map(|action| &action.changes);
            let removed =
                changes.any(|(at, hash)| *at == on && turned(doc, &path, hash) == Some(false));
            wronged.extend((!removed).then(|| spot.clone()));
        }
        Ok(wronged)
    }
}
