use std::collections::{BTreeMap, HashMap, HashSet};

use automerge::AutoCommit;
use sha2::Sha256;

use crate::app::{Declaration, DeclaredField, DeclaredTable, kind_of};
use crate::loss::{Hashed, mark};
use crate::store::Store;
use crate::workspace::{Workspace, Written};
use crate::{
    AreaId, BlockId, Cell, Changed, Document, Error, FieldId, FieldKind, FieldLoss, Mutation,
    PageId, Place, RowId, SelectOption, database, link_index,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppDrops {
    pub lost: Vec<String>,
    pub mark: String,
}

#[derive(Default)]
struct Dropping {
    lost: Vec<String>,
    hasher: Sha256,
}

impl Dropping {
    fn add(&mut self, lost: String, held: &impl serde::Serialize) -> Result<(), Error> {
        serde_json::to_writer(Hashed(&mut self.hasher), &(&lost, held))
            .map_err(|_| Error::WrongKind)?;
        self.lost.push(lost);
        Ok(())
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn drops_of(
        &mut self,
        app: &BlockId,
        declared: &Declaration,
    ) -> Result<AppDrops, Error> {
        let owned = self.owned_tables(app)?;
        let mut drops = Dropping::default();
        for (table, name) in &owned {
            match declared.tables.iter().find(|known| known.name == *name) {
                None => {
                    let (_, index) = self.table_index(table)?;
                    let cells = |(row, cells)| (row, BTreeMap::from_iter(cells));
                    let rows: Vec<(_, BTreeMap<_, _>)> = index.entries().map(cells).collect();
                    if !rows.is_empty() {
                        drops.add(format!("the Table {name} with its rows"), &rows)?;
                    }
                }
                Some(known) => self.dropped_by(table, known, &owned, &mut drops)?,
            }
        }
        Ok(AppDrops {
            lost: drops.lost,
            mark: mark(drops.hasher),
        })
    }

    pub(crate) fn reconcile_app(
        &mut self,
        app: &BlockId,
        area: &AreaId,
        declared: &Declaration,
        confirm: bool,
        template: Option<&PageId>,
    ) -> Result<Written, Error> {
        let owned = self.owned_tables(app)?;
        let drops = self.drops_of(app, declared)?.lost;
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
            let mut part = self.empty_table(&known.name, None)?;
            part.app = Some(app.clone());
            let (table, mut created) = self.write_new_table(area, part, template, None)?;
            let (_, doc) = created.new.pop().ok_or(Error::NotFound)?;
            written.absorb(created);
            ids.insert(known.name.clone(), table.clone());
            fresh.push((table, doc));
        }

        for known in &declared.tables {
            let table = ids[&known.name].clone();
            if let Some(at) = fresh.iter().position(|(id, _)| *id == table) {
                let (_, mut doc) = fresh.swap_remove(at);
                for field in database::read(&doc, &table)?.ok_or(Error::NotFound)?.fields {
                    database::mark_from_app(&mut doc, &table, &field.id)?;
                }
                let mut index = database::Index::read(&doc, &table)?;
                let live = HashMap::new();
                declare_fields(&mut doc, &mut index, &table, known, &ids, &live)?;
                let targets = database::link_targets(&doc, &table)?;
                link_index::relink(self.doc(&Document::Workspace)?, &table, &targets)?;
                written.new.push((Document::Table(table.clone()), doc));
                written.touched.push(Document::Table(table.clone()));
            } else {
                let fields = brought(self.table_doc(&table)?, &table)?;
                for field in removed(&fields, known) {
                    self.repair_automations(&table, &field.id, None, &mut written)?;
                }
                let live = self.narrowed_links(&table, known, &fields)?;
                let (doc, index) = self.table_index(&table)?;
                declare_fields(doc, index, &table, known, &ids, &live)?;
                let targets = database::link_targets(doc, &table)?;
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
            written.absorb(self.remove_table(&table, false)?);
        }
        written.absorb(self.unregister_app(app)?);
        Ok(written)
    }

    fn narrowed_links(
        &mut self,
        table: &BlockId,
        known: &DeclaredTable,
        fields: &[database::Field],
    ) -> Result<Links, Error> {
        let mut live = HashMap::new();
        for field in fields {
            let narrows = |declared: &DeclaredField| {
                declared.name == field.name && !holds_several(declared) && field.several
            };
            if known.fields.iter().any(narrows)
                && let Some(linked) = self.live_links(table, field)?
            {
                live.insert(field.id.clone(), linked);
            }
        }
        Ok(live)
    }

    fn dropped_by(
        &mut self,
        table: &BlockId,
        known: &DeclaredTable,
        owned: &[(BlockId, String)],
        drops: &mut Dropping,
    ) -> Result<(), Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let brought = brought(self.table_doc(table)?, table)?;
        let links = self.narrowed_links(table, known, &brought)?;
        let (_, index) = self.table_index(table)?;
        let mut changes = Vec::new();
        for field in &brought {
            let held = |option: Option<&Cell>| -> Vec<(&RowId, &Cell)> {
                let wanted = option.map(|cell| crate::Match::AnyOf(cell.clone()));
                let cells = index.entries();
                let cells =
                    cells.filter_map(|(row, cells)| Some((row, cells.get(field.id.as_str())?)));
                let lost = cells.filter(|(_, cell)| match &wanted {
                    Some(wanted) => crate::database_query::matches(Some(cell), wanted),
                    None => **cell != Cell::Empty,
                });
                lost.collect()
            };
            let Some(declared) = known
                .fields
                .iter()
                .find(|candidate| candidate.name == field.name)
            else {
                let held = held(None);
                if !held.is_empty() {
                    drops.add(format!("the field {} of {}", field.name, known.name), &held)?;
                }
                continue;
            };
            let kind = kind_of(&declared.kind)?;
            if kind != field.kind {
                changes.push(Mutation::SetFieldKind {
                    block: table.clone(),
                    field: field.id.clone(),
                    kind,
                    several: kind == FieldKind::Select && holds_several(declared),
                });
                continue;
            }
            if kind == FieldKind::Link {
                let target = owned.iter().find(|(_, name)| *name == declared.table);
                changes.push(Mutation::SetFieldLink {
                    block: table.clone(),
                    field: field.id.clone(),
                    table: target.map(|(target, _)| target.clone()),
                });
            }
            if field.several && !holds_several(declared) {
                let kept = |id: &str| match links.get(&field.id) {
                    Some(linked) => linked.contains(id),
                    None => field.options.iter().any(|option| {
                        option.id.as_str() == id && declared.options.contains(&option.name)
                    }),
                };
                let all = (0, usize::MAX);
                let crowded = database::surplus(index, &database, &field.id, &kept, 2, all)?;
                let crowded: HashSet<_> = crowded.shown.into_iter().map(|row| row.id).collect();
                if !crowded.is_empty() {
                    let mut held = held(None);
                    held.retain(|(row, _)| crowded.contains(row));
                    let lost = format!("all but one value of {} of {}", field.name, known.name);
                    drops.add(lost, &held)?;
                }
            }
            for option in &field.options {
                if declared.options.contains(&option.name) {
                    continue;
                }
                let held = held(Some(&Cell::Select(option.id.clone())));
                if !held.is_empty() {
                    drops.add(
                        format!("the option {} of {}", option.name, field.name),
                        &held,
                    )?;
                }
            }
        }
        if let Some(loss) = self.losses(&changes)? {
            for field in &loss.fields {
                drops.add(lost(field, &known.name), &loss.mark)?;
            }
        }
        Ok(())
    }
}

fn lost(loss: &FieldLoss, table: &str) -> String {
    let name = &loss.name;
    let first = loss.shown.first().map_or("", |lost| &lost.from);
    match (loss.rows, loss.links) {
        (1, true) => format!("the link to {first} in {name} of {table}"),
        (rows, true) => format!("the links in {name} of {table} on {rows} rows"),
        (1, false) => format!("the value “{first}” in {name} of {table}"),
        (rows, false) => {
            format!("{rows} values in {name} of {table}, such as “{first}”")
        }
    }
}

type Links = HashMap<FieldId, HashSet<String>>;

fn brought(doc: &AutoCommit, table: &BlockId) -> Result<Vec<database::Field>, Error> {
    let marked = database::from_app(doc, table)?;
    let mut fields = database::read(doc, table)?.ok_or(Error::NotFound)?.fields;
    fields.retain(|field| marked.contains(&field.id));
    Ok(fields)
}

fn already_is(
    field: &database::Field,
    declared: &DeclaredField,
    kind: FieldKind,
    ids: &BTreeMap<String, BlockId>,
) -> bool {
    field.kind == kind
        && match kind {
            FieldKind::Formula => field.formula == declared.formula,
            FieldKind::Select => field.several == holds_several(declared),
            FieldKind::Link => {
                field.several == holds_several(declared)
                    && field.link.as_ref() == ids.get(&declared.table)
            }
            _ => true,
        }
}

fn free_name(name: &str, taken: &HashSet<String>) -> String {
    let mut numbered = (2..).map(|next| format!("{name} {next}"));
    let free = numbered.find(|name| !taken.contains(name));
    free.unwrap_or_else(|| name.to_owned())
}

fn removed<'a>(
    fields: &'a [database::Field],
    known: &'a DeclaredTable,
) -> impl Iterator<Item = &'a database::Field> {
    fields.iter().filter(|field| {
        !known
            .fields
            .iter()
            .any(|declared| declared.name == field.name)
    })
}

fn declare_fields(
    doc: &mut AutoCommit,
    index: &mut database::Index,
    table: &BlockId,
    known: &DeclaredTable,
    ids: &BTreeMap<String, BlockId>,
    live: &Links,
) -> Result<(), Error> {
    let current = database::read(doc, table)?.ok_or(Error::NotFound)?.fields;
    let brought = brought(doc, table)?;
    for field in removed(&brought, known) {
        database::remove_field(doc, table, &field.id)?;
        index.forget(&field.id);
    }
    let mut taken: HashSet<String> = current.iter().map(|field| field.name.clone()).collect();
    taken.extend(known.fields.iter().map(|field| field.name.clone()));
    let added = |field: &&database::Field| !brought.iter().any(|own| own.id == field.id);
    for declared in &known.fields {
        let kind = kind_of(&declared.kind)?;
        let existing = brought.iter().find(|field| field.name == declared.name);
        let mut used = None;
        for field in current.iter().filter(added) {
            if field.name != declared.name {
                continue;
            }
            if existing.is_none() && used.is_none() && already_is(field, declared, kind, ids) {
                used = Some(field);
                continue;
            }
            let name = free_name(&field.name, &taken);
            database::rename_field(doc, table, &field.id, &name)?;
            taken.insert(name);
        }
        if let Some(field) = used {
            if kind == FieldKind::Select {
                declare_options(doc, table, &field.id, &field.options, &declared.options)?;
            }
            continue;
        }
        let (field, options) = match existing {
            Some(field) => {
                let several = holds_several(declared);
                if field.kind != kind {
                    let several = kind == FieldKind::Select && several;
                    database::set_kind(doc, index, table, &field.id, (kind, several))?;
                } else if kind == FieldKind::Select {
                    drop_options(doc, index, table, field, &declared.options)?;
                }
                hold(doc, index, table, &field.id, several, live)?;
                (field.id.clone(), field.options.clone())
            }
            None => {
                let made = database::add_field(doc, table, Place::Last, &declared.name, kind)?;
                database::mark_from_app(doc, table, &made)?;
                hold(doc, index, table, &made, holds_several(declared), live)?;
                (made, Vec::new())
            }
        };
        if kind == FieldKind::Select {
            declare_options(doc, table, &field, &options, &declared.options)?;
        }
        if kind == FieldKind::Formula {
            database::set_formula(doc, table, &field, &declared.formula)?;
        }
        if kind == FieldKind::Link {
            let target = ids.get(&declared.table).ok_or(Error::NotFound)?;
            database::set_link(doc, table, &field, Some(target))?;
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
    links: &Links,
) -> Result<(), Error> {
    let linked = links.get(field);
    let live = |id: &str| linked.is_none_or(|linked| linked.contains(id));
    let rest = database::Rest {
        field: None,
        names: &HashMap::new(),
    };
    match database::set_several(doc, index, table, field, several, &live, &rest) {
        Err(Error::NoChange | Error::WrongKind) => Ok(()),
        changed => changed,
    }
}

fn holds_several(declared: &DeclaredField) -> bool {
    declared.several.unwrap_or(declared.kind == "link")
}

fn drop_options(
    doc: &mut AutoCommit,
    index: &mut database::Index,
    table: &BlockId,
    field: &database::Field,
    declared: &[String],
) -> Result<(), Error> {
    for option in &field.options {
        if !declared.contains(&option.name) {
            database::remove_option(doc, index, table, &field.id, &option.id)?;
        }
    }
    Ok(())
}

fn declare_options(
    doc: &mut AutoCommit,
    table: &BlockId,
    field: &FieldId,
    existing: &[SelectOption],
    declared: &[String],
) -> Result<(), Error> {
    let added: Vec<&String> = declared
        .iter()
        .filter(|name| !existing.iter().any(|option| option.name == **name))
        .collect();
    for (color, name) in added.into_iter().enumerate() {
        database::add_option(doc, table, field, name, color as u8)?;
    }
    Ok(())
}
