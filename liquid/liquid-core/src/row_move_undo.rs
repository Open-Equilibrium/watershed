use std::collections::{HashMap, HashSet};

use automerge::legacy::Key;
use automerge::{AutoCommit, ChangeHash, ObjId, ReadDoc};

use crate::database::{self, CELLS, ROWS};
use crate::model::BLOCKS;
use crate::revision_hidden::by;
use crate::revision_undo::left_standing;
use crate::row_move::{Moved, RowAt, moved_key, moved_row};
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{
    Action, ActionId, Actor, BlockId, Document, Error, FieldId, Mutation, Operation, RowId,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Since {
    Changed { field: String },
    PageChanged,
    Deleted,
    MovedOn { table: String },
    NoWayBack,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveBack {
    pub from: BlockId,
    pub rows: Vec<RowId>,
    pub to: BlockId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovedSince {
    pub since: Since,
    pub by: Option<Actor>,
    pub table: String,
    pub back: Option<MoveBack>,
}

#[derive(Clone)]
struct Landing {
    stands: RowAt,
    left: RowAt,
    apart: bool,
}

fn went_to(doc: &AutoCommit, entry: &ObjId, row: &RowId, at: &[ChangeHash]) -> Option<Moved> {
    let (value, _) = doc.get_at(entry, moved_key(row), at).ok()??;
    serde_json::from_str(value.as_str()?).ok()
}

impl<S: Store> Workspace<S> {
    fn landings(&mut self, action: &Action) -> Result<Vec<Landing>, Error> {
        let mut found = Vec::new();
        for (document, hash) in &action.changes {
            let Document::Table(table) = document else {
                continue;
            };
            let Some(doc) = self.held(document)? else {
                continue;
            };
            let Some(change) = doc.get_change_by_hash(hash) else {
                continue;
            };
            let operations = change.decode().operations.into_iter();
            let rows: HashSet<RowId> = operations
                .filter_map(|op| match &op.key {
                    Key::Map(key) => moved_row(key),
                    Key::Seq(_) => None,
                })
                .collect();
            let Some(entry) = database::any_entry(doc, table).filter(|_| !rows.is_empty()) else {
                continue;
            };
            for row in rows {
                let before = went_to(doc, &entry, &row, change.deps());
                let after = went_to(doc, &entry, &row, &[*hash]);
                let here = (table.clone(), row);
                match (before, after) {
                    (None, Some(moved)) => found.push(Landing {
                        apart: moved.closed.is_some(),
                        stands: moved.to,
                        left: here,
                    }),
                    (Some(moved), None) => found.push(Landing {
                        apart: moved.closed.is_some(),
                        stands: here,
                        left: moved.to,
                    }),
                    _ => {}
                }
            }
        }
        Ok(found)
    }

    fn cells_written(
        &mut self,
        action: &Action,
        rows: &HashSet<&RowAt>,
    ) -> Result<Vec<(RowAt, FieldId)>, Error> {
        let mut found = Vec::new();
        for (document, hash) in &action.changes {
            let Document::Table(table) = document else {
                continue;
            };
            if !rows.iter().any(|(within, _)| within == table) {
                continue;
            }
            let Some(doc) = self.held(document)? else {
                continue;
            };
            for path in crate::revision_changes::written_paths(doc, hash) {
                if let [blocks, _, map, row, cells, field, ..] = &path[..]
                    && (blocks.as_str(), map.as_str(), cells.as_str()) == (BLOCKS, ROWS, CELLS)
                {
                    let at = (table.clone(), RowId::stored(row));
                    if rows.contains(&at) {
                        found.push((at, FieldId::stored(field)));
                    }
                }
            }
        }
        Ok(found)
    }

    pub(crate) fn refuse_moved_since(
        &mut self,
        actions: &[Action],
        later: &[Action],
    ) -> Result<(), Error> {
        let mut passed: HashSet<RowAt> = HashSet::new();
        let mut landed: Vec<Landing> = Vec::new();
        for action in actions {
            let found = self.landings(action)?;
            let open = |landing: &&Landing| !passed.contains(&landing.stands);
            landed.extend(found.iter().filter(open).cloned());
            passed.extend(found.into_iter().map(|landing| landing.left));
        }
        if landed.is_empty() {
            return Ok(());
        }
        let own: HashSet<&ActionId> = actions.iter().map(|action| &action.id).collect();
        let mut caused = own.clone();
        for action in later.iter().rev() {
            if let Operation::Run {
                cause: Some(cause), ..
            } = &action.operation
                && caused.contains(cause)
            {
                caused.insert(&action.id);
            }
        }
        let standing = left_standing(later.iter().rev());
        let counts =
            |action: &&Action| standing.contains(&action.id) && !caused.contains(&action.id);
        let rows: HashSet<&RowAt> = landed.iter().map(|landing| &landing.stands).collect();
        let mut written: HashMap<RowAt, (FieldId, Actor)> = HashMap::new();
        for action in later.iter().filter(counts) {
            for (at, field) in self.cells_written(action, &rows)? {
                written.entry(at).or_insert((field, by(action).clone()));
            }
        }
        let returned = |table: &BlockId| {
            actions.iter().any(|action| {
                matches!(
                    &action.operation,
                    Operation::Mutation(Mutation::DeleteTable { block }) if block == table
                )
            })
        };
        for Landing {
            stands,
            left,
            apart,
        } in &landed
        {
            let Some(name) = self.table_name(&stands.0)? else {
                continue;
            };
            let living = self.living(&stands.0, &stands.1)?;
            let there = living == *stands && self.table_index(&stands.0)?.1.at(&stands.1).is_some();
            let (since, who) = if self.table_name(&left.0)?.is_none() && !returned(&left.0) {
                (Since::NoWayBack, None)
            } else if living != *stands {
                let table = self.table_name(&living.0)?.unwrap_or_default();
                (Since::MovedOn { table }, None)
            } else if !there {
                (Since::Deleted, None)
            } else if let Some((field, who)) = written.remove(stands) {
                let database = self.database(&stands.0)?.ok_or(Error::NotFound)?;
                let field = database.field(&field).map(|field| field.name.clone());
                let field = field.unwrap_or_default();
                (Since::Changed { field }, Some(who))
            } else if let Some(action) = match apart {
                true => self.page_changed(stands, later.iter().filter(counts))?,
                false => None,
            } {
                (Since::PageChanged, Some(by(action).clone()))
            } else {
                continue;
            };
            let back = match since {
                Since::Changed { .. } | Since::PageChanged => {
                    Some(self.way_back(&landed, stands, left)?)
                }
                _ => None,
            };
            return Err(Error::MovedSince(Box::new(MovedSince {
                since,
                by: who,
                table: name,
                back,
            })));
        }
        Ok(())
    }

    fn page_changed<'a>(
        &mut self,
        (table, row): &RowAt,
        mut later: impl Iterator<Item = &'a Action>,
    ) -> Result<Option<&'a Action>, Error> {
        let page = self.row_page(table, row)?;
        let own = [Document::Page(page.clone()), Document::Comments(page)];
        Ok(later.find(|action| {
            let mut changes = action.changes.iter();
            changes.any(|(document, _)| own.contains(document))
        }))
    }

    fn way_back(
        &mut self,
        landed: &[Landing],
        stands: &RowAt,
        left: &RowAt,
    ) -> Result<MoveBack, Error> {
        let (_, index) = self.table_index(&stands.0)?;
        let mut rows: Vec<RowId> = landed
            .iter()
            .filter(|landing| landing.stands.0 == stands.0 && landing.left.0 == left.0)
            .map(|landing| landing.stands.1.clone())
            .filter(|row| index.at(row).is_some())
            .collect();
        rows.sort();
        Ok(MoveBack {
            from: stands.0.clone(),
            rows,
            to: left.0.clone(),
        })
    }
}
