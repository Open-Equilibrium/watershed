use std::collections::BTreeMap;

use automerge::AutoCommit;
use automerge::transaction::Transactable;

use crate::app::{Declaration, DeclaredTable, OWNING_APP, kind_of};
use crate::model::{self, TABLES};
use crate::store::Store;
use crate::workspace::{Workspace, Written};
use crate::{
    AreaId, BlockId, Cell, Changed, Document, Error, FieldId, FieldKind, Place, SelectOption,
    database, link_index,
};

impl<S: Store> Workspace<S> {
    pub(crate) fn reconcile_app(
        &mut self,
        app: &BlockId,
        area: &AreaId,
        declared: &Declaration,
        confirm: bool,
    ) -> Result<Written, Error> {
        let owned = self.owned_tables(app)?;
        let mut drops = Vec::new();
        for (table, name) in &owned {
            match declared.tables.iter().find(|known| known.name == *name) {
                None => {
                    if self.has_rows(table)? {
                        drops.push(format!("the Table {name} with its rows"));
                    }
                }
                Some(known) => drops.extend(self.dropped_by(table, known)?),
            }
        }
        if !drops.is_empty() && !confirm {
            return Err(Error::App(format!(
                "this change would drop {}; confirm it to apply",
                drops.join(", ")
            )));
        }

        let mut written = Written::new(Document::Workspace, Changed::Tables);
        for (table, name) in &owned {
            if !declared.tables.iter().any(|known| known.name == *name) {
                written.absorb(self.write_delete_table(table)?);
            }
        }

        let mut ids: BTreeMap<String, BlockId> = BTreeMap::new();
        let mut fresh: Vec<(BlockId, AutoCommit)> = Vec::new();
        for known in &declared.tables {
            if let Some((table, _)) = owned.iter().find(|(_, name)| *name == known.name) {
                ids.insert(known.name.clone(), table.clone());
                continue;
            }
            let (table, mut created) = self.write_create_table(area, &known.name, None)?;
            let (_, doc) = created.new.pop().ok_or(Error::NotFound)?;
            written.absorb(created);
            self.mark_owned(&table, app)?;
            ids.insert(known.name.clone(), table.clone());
            fresh.push((table, doc));
        }

        for known in &declared.tables {
            let table = ids[&known.name].clone();
            let mut targets = Vec::new();
            if let Some(at) = fresh.iter().position(|(id, _)| *id == table) {
                let (_, mut doc) = fresh.swap_remove(at);
                let mut index = database::Index::read(&doc, &table)?;
                declare_fields(&mut doc, &mut index, &table, known, &ids, &mut targets)?;
                link_index::relink(self.doc(&Document::Workspace)?, &table, &targets)?;
                written.new.push((Document::Table(table.clone()), doc));
                written.touched.push(Document::Table(table.clone()));
            } else {
                let (doc, index) = self.table_index(&table)?;
                declare_fields(doc, index, &table, known, &ids, &mut targets)?;
                link_index::relink(self.doc(&Document::Workspace)?, &table, &targets)?;
                written.touched.push(Document::Table(table.clone()));
            }
            written.changed.push(Changed::Table(table));
        }
        written.touched.sort_by_key(Document::key);
        written.touched.dedup();
        Ok(written)
    }

    pub(crate) fn delete_app_tables(&mut self, app: &BlockId) -> Result<Written, Error> {
        self.app_hosts.remove(app);
        let mut written = Written::default();
        for (table, _) in self.owned_tables(app)? {
            written.absorb(self.write_delete_table(&table)?);
        }
        written.absorb(self.unregister_app(app)?);
        Ok(written)
    }

    fn mark_owned(&mut self, table: &BlockId, app: &BlockId) -> Result<(), Error> {
        let workspace = self.doc(&Document::Workspace)?;
        let entry = model::live(workspace, TABLES, table.as_str()).ok_or(Error::NotFound)?;
        workspace.put(&entry, OWNING_APP, app.as_str())?;
        Ok(())
    }

    fn has_rows(&mut self, table: &BlockId) -> Result<bool, Error> {
        let (_, index) = self.table_index(table)?;
        Ok(index.entries().next().is_some())
    }

    fn dropped_by(&mut self, table: &BlockId, known: &DeclaredTable) -> Result<Vec<String>, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let (_, index) = self.table_index(table)?;
        let mut drops = Vec::new();
        for field in &database.fields {
            let holds = |option: Option<&Cell>| {
                index.entries().any(|(_, cells)| match option {
                    Some(cell) => cells.get(field.id.as_str()) == Some(cell),
                    None => cells
                        .get(field.id.as_str())
                        .is_some_and(|cell| *cell != Cell::Empty),
                })
            };
            let Some(declared) = known
                .fields
                .iter()
                .find(|candidate| candidate.name == field.name)
            else {
                if holds(None) {
                    drops.push(format!("the field {} of {}", field.name, known.name));
                }
                continue;
            };
            if kind_of(&declared.kind)? != field.kind || field.kind != FieldKind::Select {
                continue;
            }
            for option in &field.options {
                if !declared.options.contains(&option.name)
                    && holds(Some(&Cell::Select(option.id.clone())))
                {
                    drops.push(format!("the option {} of {}", option.name, field.name));
                }
            }
        }
        Ok(drops)
    }
}

fn declare_fields(
    doc: &mut AutoCommit,
    index: &mut database::Index,
    table: &BlockId,
    known: &DeclaredTable,
    ids: &BTreeMap<String, BlockId>,
    targets: &mut Vec<BlockId>,
) -> Result<(), Error> {
    let current = database::read(doc, table)?.ok_or(Error::NotFound)?;
    for field in &current.fields {
        if !known
            .fields
            .iter()
            .any(|declared| declared.name == field.name)
        {
            database::remove_field(doc, table, &field.id)?;
        }
    }
    for declared in &known.fields {
        let kind = kind_of(&declared.kind)?;
        let existing = current
            .fields
            .iter()
            .find(|field| field.name == declared.name);
        let (field, options) = match existing {
            Some(field) => {
                if field.kind != kind {
                    database::set_kind(doc, index, table, &field.id, kind)?;
                }
                (field.id.clone(), field.options.clone())
            }
            None => (
                database::add_field(doc, table, Place::Last, &declared.name, kind)?,
                Vec::new(),
            ),
        };
        if kind == FieldKind::Select {
            declare_options(doc, index, table, &field, &options, &declared.options)?;
        }
        if kind == FieldKind::Formula {
            database::set_formula(doc, table, &field, &declared.formula)?;
        }
        if kind == FieldKind::Link {
            let target = ids.get(&declared.table).ok_or(Error::NotFound)?;
            database::set_link(doc, table, &field, Some(target))?;
            targets.push(target.clone());
        }
    }
    Ok(())
}

fn declare_options(
    doc: &mut AutoCommit,
    index: &mut database::Index,
    table: &BlockId,
    field: &FieldId,
    existing: &[SelectOption],
    declared: &[String],
) -> Result<(), Error> {
    for option in existing {
        if !declared.contains(&option.name) {
            database::remove_option(doc, index, table, field, &option.id)?;
        }
    }
    let added: Vec<&String> = declared
        .iter()
        .filter(|name| !existing.iter().any(|option| option.name == **name))
        .collect();
    for (color, name) in added.into_iter().enumerate() {
        database::add_option(doc, table, field, name, color as u8)?;
    }
    Ok(())
}
