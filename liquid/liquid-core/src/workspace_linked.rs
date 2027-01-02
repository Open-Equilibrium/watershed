use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use crate::database::{Away, Field, Index, Unlinked};
use crate::database_query::{Gone, GroupUnit, asked_links};
use crate::grouping::{Group, Places, Positions};
use crate::model::{self, TABLES};
use crate::role::Scope;
use crate::store::Store;
use crate::{BlockId, Cell, ChartSetup, Document, Error, FieldKind, Permission, RowId, Workspace};

impl<S: Store> Workspace<S> {
    fn linking(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        field: &Field,
    ) -> Result<(Option<&Index>, Option<&Index>), Error> {
        let known = self.read_target(reader, table, field)?;
        self.table_index(table)?;
        let target = field.link.as_ref().filter(|_| known);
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
        table: &BlockId,
        field: &Field,
    ) -> Result<bool, Error> {
        let Some(target) = &field.link else {
            return Ok(false);
        };
        if self.database(target)?.is_none() {
            return Ok(false);
        }
        let (_, there) = self.table_index(target)?;
        let (members, none_moved) = (there.members, there.moved.is_empty());
        let (_, own) = self.table_index(table)?;
        if none_moved {
            own.away.remove(&field.id);
            return Ok(true);
        }
        let read = (own.links, members);
        let known = own.away.get(&field.id).filter(|known| known.read == read);
        let linked = match known {
            Some(known) => known.linked.clone(),
            None => {
                let (own, there) = (self.held_index(table), self.held_index(target));
                let moved = there.map(|there| &there.moved);
                let mut linked: BTreeMap<BlockId, Vec<(RowId, RowId)>> = BTreeMap::new();
                let mut seen = HashSet::new();
                for (_, cells) in own.into_iter().flat_map(Index::entries) {
                    let Some(Cell::Links(rows)) = cells.get(field.id.as_str()) else {
                        continue;
                    };
                    for row in rows {
                        if let Some((there, now)) = moved.and_then(|moved| moved.get(row))
                            && seen.insert(row)
                        {
                            let there = linked.entry(there.clone()).or_default();
                            there.push((now.clone(), row.clone()));
                        }
                    }
                }
                Arc::new(linked)
            }
        };
        let mut rows = HashMap::new();
        for (there, moved) in &*linked {
            if self.database(there)?.is_none() || !self.shows_table(reader, there)? {
                continue;
            }
            let known = &self.table_index(there)?.1.positions;
            let mut living: Vec<_> = moved
                .iter()
                .filter_map(|(now, row)| Some((*known.get(now)?, row)))
                .collect();
            living.sort_unstable();
            let before = rows.len();
            let living = living.into_iter().enumerate();
            rows.extend(living.map(|(at, (_, row))| (row.clone(), before + at)));
        }
        let (_, own) = self.table_index(table)?;
        let away = Away { read, linked, rows };
        own.away.insert(field.id.clone(), away);
        Ok(true)
    }

    pub(crate) fn read_linked(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        grouped: &[&Field],
    ) -> Result<(), Error> {
        for field in grouped {
            self.read_target(reader, table, field)?;
        }
        self.table_index(table)?;
        Ok(())
    }

    pub(crate) fn positions<'t>(
        &self,
        linking: impl IntoIterator<Item = (&'t BlockId, &'t Field)>,
    ) -> Vec<Positions<'_>> {
        let workspace = self.docs.get(&Document::Workspace);
        let lives = |target: &BlockId| {
            workspace.is_some_and(|held| model::live(&held.doc, TABLES, target.as_str()).is_some())
        };
        let mut known = Vec::new();
        for (table, field) in linking {
            let Some(target) = field.link.as_ref().filter(|target| lives(target)) else {
                continue;
            };
            known.extend(self.held_index(target).map(|target| &target.positions));
            let own = self.held_index(table);
            known.extend(own.and_then(|own| Some(&own.away.get(&field.id)?.rows)));
        }
        known
    }

    pub(crate) fn places(
        &self,
        table: &BlockId,
        field: &Field,
        unit: GroupUnit,
        empty: Option<bool>,
    ) -> Result<Places<'_>, Error> {
        let stride = self.stride(unit);
        Places::new(
            field,
            stride,
            self.positions([(table, field)]),
            empty,
            field.absent(),
        )
    }

    pub(crate) fn both_places(
        &self,
        table: &BlockId,
        [group, sub]: [&Field; 2],
        unit: GroupUnit,
        empty: Option<bool>,
    ) -> Result<(Places<'_>, Places<'_>), Error> {
        let sub = self.places(table, sub, unit, Some(false))?;
        Ok((self.places(table, group, unit, empty)?, sub))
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
            let away = own.away.get(&field.id).map(|away| &away.rows);
            let known = own.unlinked.get(&field.id);
            let same = |known: &&Unlinked| known.read == read && known.away.as_ref() == away;
            let rows = match known.filter(same) {
                Some(known) => known.rows.clone(),
                None => {
                    let live = |id: &&RowId| target.is_some_and(|known| known.holds(id, away));
                    let linked =
                        own.entries()
                            .filter_map(|(_, cells)| match cells.get(field.id.as_str()) {
                                Some(Cell::Links(linked)) => Some(linked),
                                _ => None,
                            });
                    let found = linked.flatten().filter(|id| !live(id));
                    let rows = Arc::new(found.cloned().collect());
                    let known = Unlinked {
                        read,
                        away: away.cloned(),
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

    pub(crate) fn counted_homes(
        &mut self,
        table: &BlockId,
        setup: &ChartSetup,
    ) -> Result<HashSet<BlockId>, Error> {
        let mut homes = HashSet::new();
        let Some(database) = self.database(table)? else {
            return Ok(homes);
        };
        for field in asked_links(&database, &setup.filters) {
            if !self.read_target(&Permission::Owner, table, field)? {
                continue;
            }
            if let Some(target) = field.link.as_ref().filter(|_| setup.over_time) {
                let places = self.moved_on(target)?.into_values().flatten();
                homes.extend(places.map(|(there, _)| there));
            } else if let Some(away) = self.table_index(table)?.1.away.get(&field.id) {
                homes.extend(away.linked.keys().cloned());
            }
        }
        Ok(homes)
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
        let away = own.away.get(&field.id).map(|away| &away.rows);
        for (_, cells) in own.entries() {
            if let Some(Cell::Links(linked)) = cells.get(field.id.as_str()) {
                let known = linked.iter();
                let known = known.filter(|id| target.holds(id, away));
                live.extend(known.map(|id| id.to_string()));
            }
        }
        Ok(Some(live))
    }
}
