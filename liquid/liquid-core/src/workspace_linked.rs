use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::database::{Field, Index, Unlinked};
use crate::database_query::{Gone, GroupUnit};
use crate::grouping::{Group, Places, Positions};
use crate::model::{self, TABLES};
use crate::store::Store;
use crate::{BlockId, Cell, Document, Error, FieldKind, RowId, Workspace};

impl<S: Store> Workspace<S> {
    fn linking(
        &mut self,
        table: &BlockId,
        field: &Field,
    ) -> Result<(Option<&Index>, Option<&Index>), Error> {
        let mut target = field.link.as_ref();
        if let Some(linked) = target
            && !self.read_target(linked)?
        {
            target = None;
        }
        self.table_index(table)?;
        let target = target.and_then(|target| self.held_index(target));
        Ok((self.held_index(table), target))
    }

    pub(crate) fn read_target(&mut self, target: &BlockId) -> Result<bool, Error> {
        let known = self.database(target)?.is_some();
        if known {
            self.table_index(target)?;
        }
        Ok(known)
    }

    pub(crate) fn read_linked(&mut self, table: &BlockId, grouped: &[&Field]) -> Result<(), Error> {
        for target in grouped.iter().filter_map(|field| field.link.as_ref()) {
            self.read_target(target)?;
        }
        self.table_index(table)?;
        Ok(())
    }

    pub(crate) fn positions<'t>(
        &self,
        targets: impl IntoIterator<Item = &'t BlockId>,
    ) -> Vec<Positions<'_>> {
        let workspace = self.docs.get(&Document::Workspace);
        let lives = |target: &BlockId| {
            workspace.is_some_and(|held| model::live(&held.doc, TABLES, target.as_str()).is_some())
        };
        let targets = targets.into_iter().filter(|target| lives(target));
        let indexes = targets.filter_map(|target| self.held_index(target));
        indexes.map(|index| &index.positions).collect()
    }

    pub(crate) fn places(
        &self,
        field: &Field,
        unit: GroupUnit,
        empty: Option<bool>,
    ) -> Result<Places<'_>, Error> {
        Places::new(field, unit, self.positions(&field.link), empty)
    }

    pub(crate) fn both_places(
        &self,
        [group, sub]: [&Field; 2],
        unit: GroupUnit,
        empty: Option<bool>,
    ) -> Result<(Places<'_>, Places<'_>), Error> {
        let sub = self.places(sub, unit, Some(false))?;
        Ok((self.places(group, unit, empty)?, sub))
    }

    pub(crate) fn name_groups<'a, R: 'a>(
        &mut self,
        grouped: &[&Field],
        groups: impl Iterator<Item = &'a mut Group<R>>,
    ) -> Result<(), Error> {
        let targets = grouped.iter().filter_map(|field| field.link.as_ref());
        self.name_linked(&targets.collect::<Vec<_>>(), groups)
    }

    pub(crate) fn name_linked<'a, R: 'a>(
        &mut self,
        targets: &[&BlockId],
        groups: impl Iterator<Item = &'a mut Group<R>>,
    ) -> Result<(), Error> {
        let groups = groups.filter_map(|group| match &group.value {
            Cell::Links(rows) => Some((rows.first()?.clone(), &mut group.linked)),
            _ => None,
        });
        let groups: Vec<_> = groups.collect();
        let rows: Vec<RowId> = groups.iter().map(|(row, _)| row.clone()).collect();
        if rows.is_empty() {
            return Ok(());
        }
        let mut names = HashMap::new();
        for target in targets {
            names.extend(self.row_names(target, Some(&rows))?);
        }
        for (row, linked) in groups {
            *linked = names.get(&row).cloned();
        }
        Ok(())
    }

    pub(crate) fn gone_links<'a>(
        &mut self,
        table: &BlockId,
        fields: impl IntoIterator<Item = &'a Field>,
    ) -> Result<Gone, Error> {
        let mut gone = Gone::default();
        for field in fields {
            if gone.knows(&field.id) {
                continue;
            }
            let (Some(own), target) = self.linking(table, field)? else {
                continue;
            };
            let read = (own.links, target.map(|target| target.members));
            let known = own.unlinked.get(&field.id);
            let rows = match known.filter(|known| known.read == read) {
                Some(known) => known.rows.clone(),
                None => {
                    let live = |id| target.is_some_and(|known| known.positions.contains_key(id));
                    let found = own.entries().filter(|(_, cells)| {
                        matches!(
                            cells.get(field.id.as_str()),
                            Some(Cell::Links(linked)) if !linked.iter().any(live)
                        )
                    });
                    let rows = Arc::new(found.map(|(row, _)| row.clone()).collect());
                    let known = Unlinked {
                        read,
                        rows: Arc::clone(&rows),
                    };
                    let (_, own) = self.table_index(table)?;
                    own.unlinked.insert(field.id.clone(), known);
                    rows
                }
            };
            gone.add(field.id.clone(), rows);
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
