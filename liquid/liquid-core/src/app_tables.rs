use std::collections::{BTreeMap, HashMap};

use automerge::AutoCommit;
use automerge::transaction::Transactable;

use automerge::{ObjType, ROOT};

use crate::app::{
    CONNECTIONS, Declaration, DeclaredField, DeclaredTable, ENTRY, OWNING_APP, kind_of,
    read_connections, read_files,
};
use crate::model::{self, TABLES};
use crate::store::Store;
use crate::workspace::{Workspace, Written};
use crate::workspace_template::remap;
use crate::{
    AreaId, BlockId, Cell, Changed, Document, Error, FieldId, FieldKind, PageId, Place,
    SelectOption, ViewId, database, link_index,
};

impl<S: Store> Workspace<S> {
    pub(crate) fn drops_of(
        &mut self,
        app: &BlockId,
        declared: &Declaration,
    ) -> Result<Vec<String>, Error> {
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
        Ok(drops)
    }

    pub(crate) fn reconcile_app(
        &mut self,
        app: &BlockId,
        area: &AreaId,
        declared: &Declaration,
        confirm: bool,
    ) -> Result<Written, Error> {
        let owned = self.owned_tables(app)?;
        let drops = self.drops_of(app, declared)?;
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
            let (table, mut created) = self.write_create_table(area, &known.name, None, None)?;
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
        self.release_app(app);
        let mut written = Written::default();
        for (table, _) in self.owned_tables(app)? {
            written.absorb(self.write_delete_table(&table)?);
        }
        written.absorb(self.unregister_app(app)?);
        Ok(written)
    }

    pub(crate) fn write_duplicate_app(
        &mut self,
        page: &PageId,
        after: Option<&ViewId>,
        source: &BlockId,
        title: &str,
    ) -> Result<Written, Error> {
        let area = self.area_of(page)?;
        let (entry, files, connections) = {
            let doc = self.app_doc(source)?;
            (
                model::string(doc, &ROOT, ENTRY).unwrap_or_default(),
                read_files(doc, &ROOT)?,
                read_connections(doc, &ROOT),
            )
        };
        let owned = self.owned_tables(source)?;
        let app = BlockId::new()?;
        let mut written = Written::default();
        let mut ids: Vec<(String, String)> = Vec::new();
        let mut copies = Vec::new();
        for (table, name) in &owned {
            let (copy, mut made) = self.write_create_table(&area, name, Some(table), None)?;
            let (_, doc) = made.new.pop().ok_or(Error::NotFound)?;
            written.absorb(made);
            self.mark_owned(&copy, &app)?;
            ids.push((table.to_string(), copy.to_string()));
            copies.push((copy, doc));
        }
        for (copy, mut doc) in copies {
            remap(&mut doc, &ROOT, &ids)?;
            let targets: Vec<BlockId> =
                database::read(&doc, &copy)?.map_or_else(Vec::new, |read| {
                    read.fields
                        .iter()
                        .filter_map(|field| field.link.clone())
                        .collect()
                });
            link_index::relink(self.doc(&Document::Workspace)?, &copy, &targets)?;
            written.touched.push(Document::Table(copy.clone()));
            written.changed.push(Changed::Table(copy.clone()));
            written.new.push((Document::Table(copy), doc));
        }
        let mut doc = self.new_app_document(&area, &entry, &files)?;
        let map = doc.put_object(ROOT, CONNECTIONS, ObjType::Map)?;
        for (alias, table) in &connections {
            let target = ids
                .iter()
                .find(|(old, _)| old == table.as_str())
                .map_or_else(|| table.to_string(), |(_, new)| new.clone());
            doc.put(&map, alias.as_str(), target)?;
        }
        let mut placed = self.place_new_app(page, after, &app, title, doc, written)?;
        for (table, copy) in &ids {
            let (table, copy) = (BlockId::stored(table), BlockId::stored(copy));
            self.copy_row_pages(&table, &copy, &mut placed)?;
        }
        placed.absorb(self.register_app(&app, page, title)?);
        Ok(placed)
    }

    fn mark_owned(&mut self, table: &BlockId, app: &BlockId) -> Result<(), Error> {
        let workspace = self.doc(&Document::Workspace)?;
        let entry = model::live(workspace, TABLES, table.as_str()).ok_or(Error::NotFound)?;
        workspace.put(&entry, OWNING_APP, app.as_str())?;
        Ok(())
    }

    fn has_rows(&mut self, table: &BlockId) -> Result<bool, Error> {
        let (_, index) = self.table_index(table)?;
        Ok(!index.rows.is_empty())
    }

    fn dropped_by(&mut self, table: &BlockId, known: &DeclaredTable) -> Result<Vec<String>, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let (_, index) = self.table_index(table)?;
        let mut drops = Vec::new();
        for field in &database.fields {
            let holds = |option: Option<&Cell>| {
                index.entries().any(|(_, cells)| match option {
                    Some(cell) => {
                        let wanted = crate::Match::AnyOf(cell.clone());
                        crate::database_query::matches(cells.get(field.id.as_str()), &wanted)
                    }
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
            if kind_of(&declared.kind)? != field.kind {
                continue;
            }
            if field.several && !holds_several(declared) {
                let crowded = database::surplus(index, &database, &field.id, (0, 0))?.count;
                if crowded > 0 {
                    drops.push(format!(
                        "all but one value of {} of {}",
                        field.name, known.name
                    ));
                }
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
                let several = holds_several(declared);
                if field.kind != kind {
                    let several = kind == FieldKind::Select && several;
                    database::set_kind(doc, index, table, &field.id, (kind, several))?;
                }
                hold(doc, index, table, &field.id, several)?;
                (field.id.clone(), field.options.clone())
            }
            None => {
                let made = database::add_field(doc, table, Place::Last, &declared.name, kind)?;
                hold(doc, index, table, &made, holds_several(declared))?;
                (made, Vec::new())
            }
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

fn hold(
    doc: &mut AutoCommit,
    index: &mut database::Index,
    table: &BlockId,
    field: &FieldId,
    several: bool,
) -> Result<(), Error> {
    let names = HashMap::new();
    match database::set_several(doc, index, table, field, several, None, &names) {
        Err(Error::NoChange | Error::WrongKind) => Ok(()),
        changed => changed,
    }
}

fn holds_several(declared: &DeclaredField) -> bool {
    declared.several.unwrap_or(declared.kind == "link")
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
