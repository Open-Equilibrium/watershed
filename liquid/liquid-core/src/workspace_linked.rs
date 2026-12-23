use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use crate::database::{Field, Index, Unlinked};
use crate::database_query::{Gone, GroupUnit};
use crate::grouping::{Group, Places, Positions};
use crate::role::Scope;
use crate::store::Store;
use crate::{BlockId, Cell, Error, FieldKind, Permission, RowId, Workspace};

impl<S: Store> Workspace<S> {
    fn linking(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        field: &Field,
    ) -> Result<(Option<&Index>, Option<&Index>), Error> {
        let mut target = field.link.as_ref();
        if let Some(linked) = target
            && !self.read_target(reader, linked)?
        {
            target = None;
        }
        self.table_index(table)?;
        let target = target.and_then(|target| self.held_index(target));
        Ok((self.held_index(table), target))
    }

    pub(crate) fn shows_table(
        &mut self,
        reader: &Permission,
        table: &BlockId,
    ) -> Result<bool, Error> {
        if matches!(reader, Permission::Owner) {
            return Ok(true);
        }
        let scope = Scope::Table(table.clone());
        Ok(self.permission_allows(reader, &scope)?.read)
    }

    pub(crate) fn read_target(
        &mut self,
        reader: &Permission,
        target: &BlockId,
    ) -> Result<bool, Error> {
        if self.database(target)?.is_none() {
            return Ok(false);
        }
        let mut moved: BTreeMap<BlockId, Vec<(RowId, RowId)>> = BTreeMap::new();
        for (row, (table, now)) in &self.table_index(target)?.1.moved {
            let there = moved.entry(table.clone()).or_default();
            there.push((now.clone(), row.clone()));
        }
        let mut away = HashMap::new();
        for (table, rows) in moved {
            if self.database(&table)?.is_none() || !self.shows_table(reader, &table)? {
                continue;
            }
            let known = &self.table_index(&table)?.1.positions;
            let before = away.len();
            let mut living: Vec<_> = rows
                .into_iter()
                .filter_map(|(now, row)| Some((*known.get(&now)?, row)))
                .collect();
            living.sort_unstable();
            let living = living.into_iter().enumerate();
            away.extend(living.map(|(at, (_, row))| (row, before + at)));
        }
        self.table_index(target)?.1.send_away(away);
        Ok(true)
    }

    pub(crate) fn read_linked(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        grouped: &[&Field],
    ) -> Result<(), Error> {
        for target in grouped.iter().filter_map(|field| field.link.as_ref()) {
            self.read_target(reader, target)?;
        }
        self.table_index(table)?;
        Ok(())
    }

    pub(crate) fn positions<'t>(
        &self,
        targets: impl IntoIterator<Item = &'t BlockId>,
    ) -> Vec<Positions<'_>> {
        let indexes = targets.into_iter().filter_map(|t| self.held_index(t));
        let known = indexes.flat_map(|index| [&index.positions, &index.away]);
        known.collect()
    }

    pub(crate) fn places(&self, field: &Field, unit: GroupUnit) -> Result<Places<'_>, Error> {
        Places::new(field, unit, self.positions(&field.link))
    }

    pub(crate) fn both_places(
        &self,
        [group, sub]: [&Field; 2],
        unit: GroupUnit,
    ) -> Result<(Places<'_>, Places<'_>), Error> {
        Ok((self.places(group, unit)?, self.places(sub, unit)?))
    }

    pub(crate) fn name_groups<'a, R: 'a>(
        &mut self,
        reader: &Permission,
        grouped: &[&Field],
        groups: impl Iterator<Item = &'a mut Group<R>>,
    ) -> Result<(), Error> {
        let targets = grouped.iter().filter_map(|field| field.link.as_ref());
        self.name_linked(reader, &targets.collect::<Vec<_>>(), groups)
    }

    pub(crate) fn name_linked<'a, R: 'a>(
        &mut self,
        reader: &Permission,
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
            names.extend(self.row_names(reader, target, Some(&rows))?);
        }
        for (row, linked) in groups {
            *linked = names.get(&row).cloned();
        }
        Ok(())
    }

    pub(crate) fn gone_links<'a>(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        fields: impl IntoIterator<Item = &'a Field>,
    ) -> Result<Gone, Error> {
        let mut gone = Gone::default();
        for field in fields {
            if gone.knows(&field.id) {
                continue;
            }
            let (Some(own), target) = self.linking(reader, table, field)? else {
                continue;
            };
            let read = (own.links, target.map(|target| target.members));
            let known = own.unlinked.get(&field.id);
            let rows = match known.filter(|known| known.read == read) {
                Some(known) => known.rows.clone(),
                None => {
                    let live = |id| target.is_some_and(|known| known.holds(id));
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
        let (Some(own), Some(target)) = self.linking(&Permission::Owner, table, field)? else {
            return Ok(Some(live));
        };
        for (_, cells) in own.entries() {
            if let Some(Cell::Links(linked)) = cells.get(field.id.as_str()) {
                let known = linked.iter();
                let known = known.filter(|id| target.holds(id));
                live.extend(known.map(|id| id.to_string()));
            }
        }
        Ok(Some(live))
    }
}
