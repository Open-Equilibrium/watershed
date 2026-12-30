use crate::import_plan::shorten;
use crate::store::Store;
use crate::table_import::{
    ImportChoices, ImportPlace, ImportProgress, Imported, ImportedTable, TableImport,
};
use crate::told_name::{ToldName, quoted};
use crate::workspace::{Loaded, Workspace, Written};
use crate::workspace_index::page_entry;
use crate::{
    Actor, BlockId, Changed, Document, Error, Mutation, Origin, Region, Request, RowCount,
    TableChange, model,
};

const NAMED: usize = 5;

pub(crate) fn imported_into(made: &[(BlockId, String)], tables: &[TableChange]) -> String {
    let count = |rows: usize, did: &str| match rows {
        1 => format!("1 row {did}"),
        rows => format!("{rows} rows {did}"),
    };
    let told = tables.iter().take(NAMED).map(|change| {
        let made = made.iter().find(|(table, _)| *table == change.table);
        let name = match made {
            Some((_, name)) => format!("the new Table {}", quoted(name)),
            None => ToldName::Table(change.table.clone()).later(),
        };
        let RowCount { added, changed, .. } = change.counted();
        let rows = match (added, changed) {
            (0, 0) => "no rows".to_owned(),
            (added, 0) => count(added, "added"),
            (0, changed) => count(changed, "changed"),
            (added, changed) => format!("{}, {changed} changed", count(added, "added")),
        };
        format!("{name}: {rows}")
    });
    let told: Vec<String> = told.collect();
    let more = tables.len().saturating_sub(NAMED);
    match (told.is_empty(), more) {
        (true, _) => String::new(),
        (_, 0) => format!(" into {}", told.join("; ")),
        _ => format!(" into {}; and {more} more", told.join("; ")),
    }
}

impl<S: Store> Workspace<S> {
    pub fn import_tables(
        &mut self,
        (actor, origin): (Actor, Origin),
        import: &TableImport,
        (place, choices): (Option<&ImportPlace>, &ImportChoices),
        region: &Region,
        progress: Option<&ImportProgress>,
    ) -> Result<Imported, Error> {
        let mut plan = self.import_plan(import, place, choices, region)?;
        let unmatched = choices.by_name && plan.check.sheets.iter().any(|it| it.unmatched);
        if !plan.check.fits || unmatched || plan.tables.is_empty() {
            shorten(&mut plan.check);
            return Ok(Imported {
                check: plan.check,
                applied: None,
                tables: Vec::new(),
            });
        }
        let mut tables = Vec::new();
        for change in &plan.tables {
            let count = change.counted();
            let old = change.rows.iter().filter(|row| !row.added);
            let made = plan.made.iter().find(|(table, _)| *table == change.table);
            let name = match made {
                Some((_, name)) => name.clone(),
                None => self.table_name(&change.table)?.unwrap_or_default(),
            };
            tables.push(ImportedTable {
                table: change.table.clone(),
                name,
                added: count.added,
                changed: count.changed,
                values: old.map(|row| row.cells.len()).sum(),
            });
        }
        let files = import.sheets.iter().zip(&plan.check.sheets);
        let files: Vec<&str> = files
            .filter(|(_, check)| check.new + check.changed > 0)
            .map(|(sheet, _)| sheet.file.as_str())
            .collect();
        let file = match files.as_slice() {
            [one] => (*one).to_owned(),
            files => format!("{} files", files.len()),
        };
        if let Some(progress) = progress {
            progress.starts(plan.tables.iter().map(|it| it.rows.len()).sum());
        }
        self.importing = progress.cloned();
        let applied = self.apply(Request {
            actor,
            origin,
            mutation: Mutation::ImportTables {
                file,
                place: place.cloned().filter(|_| !plan.made.is_empty()),
                made: plan.made,
                tables: plan.tables,
            },
        });
        self.importing = None;
        shorten(&mut plan.check);
        Ok(Imported {
            check: plan.check,
            applied: Some(applied?),
            tables,
        })
    }

    pub(crate) fn write_import_tables(
        &mut self,
        place: Option<&ImportPlace>,
        made: &[(BlockId, String)],
        tables: &[TableChange],
        by_person: bool,
    ) -> Result<Written, Error> {
        let mut written = Written::default();
        let mut created = None;
        let mut last = model::LastKeys::new();
        let mut below = match place {
            Some(ImportPlace::Page { after, .. }) => after.clone(),
            _ => None,
        };
        for (table, name) in made {
            let mut new = match place.ok_or(Error::NotFound)? {
                ImportPlace::Area { area, parent } => {
                    let (page, doc, mut new) =
                        self.new_last_page(area, parent.as_ref(), name, &mut last)?;
                    let document = Document::Page(page.clone());
                    self.docs.insert(document, Loaded::new(doc, 0));
                    created.get_or_insert(new.created.clone());
                    new.index.push(page_entry(&page, name));
                    new.absorb(self.write_named_table((&page, None), (name, ""), table, None)?);
                    new
                }
                ImportPlace::Page { page, .. } => {
                    let place = (page, below.as_ref());
                    let new = self.write_named_table(place, (name, name), table, None)?;
                    if let Some(crate::Created::Block { view, .. }) = &new.created {
                        below = Some(view.clone());
                    }
                    created.get_or_insert(new.created.clone());
                    new
                }
            };
            self.hold_new(&mut new);
            written.absorb(new);
        }
        let mut tables = tables.to_vec();
        for change in &mut tables {
            if made.iter().any(|(table, _)| *table == change.table) {
                self.onto_first_field(change)?;
            }
        }
        written.absorb(self.write_change_tables(&tables, by_person)?);
        written
            .changed
            .extend(made.iter().map(|(table, _)| Changed::Table(table.clone())));
        written.created = created.flatten();
        Ok(written)
    }
}
