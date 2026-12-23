use std::collections::HashSet;
use std::sync::Arc;

use crate::database::{Database, Field, Index, Unlinked};
use crate::database_query::{Gone, asks_for_links};
use crate::store::Store;
use crate::{BlockId, Cell, Error, FieldKind, Filter, Workspace};

impl<S: Store> Workspace<S> {
    fn linking(
        &mut self,
        table: &BlockId,
        field: &Field,
    ) -> Result<(Option<&Index>, Option<&Index>), Error> {
        let mut target = field.link.as_ref();
        if let Some(linked) = target {
            if self.database(linked)?.is_some() {
                self.table_index(linked)?;
            } else {
                target = None;
            }
        }
        self.table_index(table)?;
        let target = target.and_then(|target| self.held_index(target));
        Ok((self.held_index(table), target))
    }

    pub(crate) fn gone_links<'a>(
        &mut self,
        table: &BlockId,
        database: &Database,
        filters: impl IntoIterator<Item = &'a Filter>,
    ) -> Result<Gone, Error> {
        let mut gone = Gone::default();
        for filter in filters {
            if !asks_for_links(database, filter) || gone.knows(&filter.field) {
                continue;
            }
            let (Some(own), target) = self.linking(table, database.field(&filter.field)?)? else {
                continue;
            };
            let read = (own.links, target.map(|target| target.members));
            let known = own.unlinked.get(&filter.field);
            let rows = match known.filter(|known| known.read == read) {
                Some(known) => known.rows.clone(),
                None => {
                    let live = |id| target.is_some_and(|known| known.positions.contains_key(id));
                    let found = own.entries().filter(|(_, cells)| {
                        matches!(
                            cells.get(filter.field.as_str()),
                            Some(Cell::Links(linked)) if !linked.iter().any(live)
                        )
                    });
                    let rows = Arc::new(found.map(|(row, _)| row.clone()).collect());
                    let known = Unlinked {
                        read,
                        rows: Arc::clone(&rows),
                    };
                    let (_, own) = self.table_index(table)?;
                    own.unlinked.insert(filter.field.clone(), known);
                    rows
                }
            };
            gone.add(filter.field.clone(), rows);
        }
        Ok(gone)
    }

    pub(crate) fn live_links(
        &mut self,
        table: &BlockId,
        field: &Field,
    ) -> Result<Option<HashSet<String>>, Error> {
        if field.kind != FieldKind::Link {
            return Ok(None);
        }
        let mut live = HashSet::new();
        let (Some(own), Some(target)) = self.linking(table, field)? else {
            return Ok(Some(live));
        };
        for (_, cells) in own.entries() {
            if let Some(Cell::Links(linked)) = cells.get(field.id.as_str()) {
                let known = linked.iter();
                let known = known.filter(|id| target.positions.contains_key(*id));
                live.extend(known.map(|id| id.to_string()));
            }
        }
        Ok(Some(live))
    }
}
