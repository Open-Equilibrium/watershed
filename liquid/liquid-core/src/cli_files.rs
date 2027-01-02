use liquid_channel::Failure;
use serde_json::{Map, Value, json};

use crate::cli::{Answer, Call, answer, missing, usage};
use crate::cli_table::{field_named, split};
use crate::csv_file::MAX_IMPORTED_ROWS;
use crate::store::Store;
use crate::told_name::quoted;
use crate::{
    Actor, AreaId, BlockId, Changed, ColumnCheck, ColumnTo, Error, FieldId, ImportCheck,
    ImportChoices, ImportMisfit, ImportPlace, Origin, Region, SameRows, SheetCheck, SheetChoices,
    TableImport, Workspace, clipboard_cells,
};

const SHOWN: usize = 20;

fn region(call: &Call) -> Result<Region, Failure> {
    let comma = call.is_set("decimal-comma")?;
    Ok(Region {
        decimal: if comma { ',' } else { '.' },
        group: if comma { '.' } else { ',' },
        day_first: call.is_set("day-first")?,
        currency: "USD".into(),
        language: "en".into(),
        months: Vec::new(),
    })
}

fn column_json(column: &ColumnCheck) -> Value {
    let mut told = json!({"name": column.name});
    match column.to {
        ColumnTo::LeaveOut => {
            told["to"] = json!("left out");
            return told;
        }
        ColumnTo::New => told["to"] = json!("a new field"),
        ColumnTo::Field(_) => told["to"] = json!(column.field),
    }
    told["kind"] = json!(column.kind.kind_name());
    if column.kind.several {
        told["several"] = json!(true);
    }
    if let Some(table) = &column.linked {
        told["links_to"] = json!(table);
    }
    if !column.options.is_empty() {
        told["new_options"] = json!(column.options.iter().take(SHOWN).collect::<Vec<_>>());
    }
    if column.kind.unsure {
        told["unsure"] = json!(column.samples);
    }
    if column.errors > 0 {
        told["errors_left_empty"] = json!(column.errors);
    }
    if let Some(misfit) = &column.misfit {
        let done = match (misfit.answer, &misfit.as_text) {
            (ImportMisfit::AsText, Some(field)) => format!("text in {field}"),
            (ImportMisfit::AddRows, Some(field)) => format!("new rows, the rest text in {field}"),
            (ImportMisfit::AddRows, None) => "new rows".into(),
            _ => "left empty".into(),
        };
        told["misfits"] =
            json!({"rows": misfit.count, "examples": misfit.examples, "become": done});
    }
    told
}

fn sheet_json(sheet: &SheetCheck) -> Value {
    let mut told = json!({
        "file": sheet.file,
        "rows": sheet.rows,
        "added": sheet.new,
        "changed": sheet.changed,
        "same": sheet.same,
        "columns": sheet.columns.iter().map(column_json).collect::<Vec<_>>(),
    });
    let Some(table) = &sheet.into else {
        return told;
    };
    told["table"] = json!(table.to_string());
    let same = sheet.same_by.clone().map(ColumnTo::Field);
    let mut columns = sheet.columns.iter();
    let same = columns.find(|column| Some(&column.to) == same.as_ref());
    told["same_by"] = json!(same.map(|column| &column.field));
    for (key, names) in [("twice", &sheet.twice), ("ambiguous", &sheet.several)] {
        if !names.is_empty() {
            told[key] = json!(names.iter().take(SHOWN).collect::<Vec<_>>());
        }
    }
    if sheet.unnamed > 0 {
        told["unnamed"] = json!(sheet.unnamed);
    }
    let changes = sheet.changes.iter().take(SHOWN).map(|change| {
        let cells = change.cells.iter();
        let cells = cells.map(|cell| (cell.field.clone(), json!([cell.old, cell.new])));
        json!({"row": change.row, "cells": cells.collect::<Map<_, _>>()})
    });
    told["changes"] = changes.collect();
    told
}

impl<S: Store> Workspace<S> {
    pub fn agent_import(
        &mut self,
        actor: &Actor,
        args: &Value,
        import: &TableImport,
        changed: &mut Vec<Changed>,
    ) -> Answer {
        let call = &mut Call {
            permission: &self.authority(actor)?,
            actor,
            args,
            changed,
        };
        let dry = call.is_set("dry-run")?;
        let region = region(call)?;
        let into = match call.text("into")? {
            Some(given) => Some(self.table_given(call, given)?),
            None => None,
        };
        let place = match &into {
            Some(_) if call.text("under")?.is_some() || call.text("area")?.is_some() => {
                return Err(usage("--into takes neither --under nor --area."));
            }
            Some(_) => None,
            None if dry && self.areas()?.is_empty() => Some((AreaId::new()?, None)),
            None => Some(self.placement(call)?),
        };
        let place = place.map(|(area, parent)| ImportPlace::Area { area, parent });
        let mut choices = self.sheet_choices(call, into.as_ref(), import.sheets.len())?;
        let place = place.as_ref();
        let maps = call.strings("map")?;
        let mut check = if maps.is_empty() || into.is_none() {
            self.check_import(import, place, &choices, &region)?
        } else {
            let mut headings = choices.clone();
            headings.sheets[0].same = Some(SameRows::AddAll);
            self.check_import(import, place, &headings, &region)?
        };
        let mut sheets = check.sheets.iter();
        if let Some((line, file)) = sheets.find_map(|it| Some((it.unclosed?, &it.file))) {
            let file = quoted(file);
            let told = format!("{file} ends inside a quoted text that opens in line {line}.");
            return Err(Error::Refused(told).into());
        }
        if self.columns_chosen(call, maps, (into.as_ref(), &check), &mut choices)? {
            check = self.check_import(import, place, &choices, &region)?;
        }
        if !check.fits {
            return Err(clipboard_cells::limit("rows", MAX_IMPORTED_ROWS).into());
        }
        self.may_fill(call, &check)?;
        let mut told = json!({
            "files": check.sheets.iter().map(sheet_json).collect::<Vec<_>>(),
        });
        if dry {
            told["dry_run"] = json!(true);
            return Ok(told);
        }
        let done = self.import_tables(
            (actor.clone(), Origin::Cli),
            import,
            (place, &choices),
            &region,
            None,
        )?;
        let applied = done.applied.ok_or(Error::NoChange)?;
        call.changed.extend(applied.changed.iter().cloned());
        let made = done.tables.iter().map(|table| {
            json!({
                "id": table.table.to_string(),
                "name": table.name,
                "added": table.added,
                "changed": table.changed,
            })
        });
        told["tables"] = made.collect();
        if let (Value::Object(told), Value::Object(done)) = (&mut told, answer(&applied)) {
            told.extend(done);
        }
        Ok(told)
    }

    fn sheet_choices(
        &mut self,
        call: &Call,
        into: Option<&BlockId>,
        sheets: usize,
    ) -> Result<ImportChoices, Failure> {
        let add_all = call.is_set("add-all")?;
        let same = match (into, call.text("same")?) {
            (_, Some(_)) if add_all => {
                return Err(usage("--same and --add-all do not go together."));
            }
            (None, Some(_)) => return Err(usage("--same goes with --into.")),
            (None, None) if add_all => return Err(usage("--add-all goes with --into.")),
            (Some(table), Some(name)) => {
                let database = self.database(table)?.ok_or_else(|| missing("Table"))?;
                Some(SameRows::By(field_named(&database, name)?.id.clone()))
            }
            _ if add_all => Some(SameRows::AddAll),
            _ => None,
        };
        if into.is_some() && sheets != 1 {
            return Err(usage("--into takes one file at a time."));
        }
        let sheet = SheetChoices {
            into: into.cloned(),
            same,
            ..SheetChoices::default()
        };
        Ok(ImportChoices {
            sheets: vec![sheet; sheets],
            by_name: false,
        })
    }

    fn columns_chosen(
        &mut self,
        call: &Call,
        maps: Vec<&str>,
        (into, check): (Option<&BlockId>, &ImportCheck),
        choices: &mut ImportChoices,
    ) -> Result<bool, Failure> {
        let mut asked = Vec::new();
        for pair in maps {
            let (column, field) = split(pair)?;
            let table = into.ok_or_else(|| usage("--map goes with --into."))?;
            let database = self.database(table)?.ok_or_else(|| missing("Table"))?;
            let field = field_named(&database, field)?.id.clone();
            asked.push((column, ColumnTo::Field(field)));
        }
        let left = call.strings("leave-out")?.into_iter();
        asked.extend(left.map(|column| (column, ColumnTo::LeaveOut)));
        for (name, to) in &asked {
            let mut found = false;
            for (sheet, choices) in check.sheets.iter().zip(&mut choices.sheets) {
                let same = sheet.columns.iter().enumerate();
                let same = same.filter(|(_, column)| column.name == *name);
                let same: Vec<_> = same.map(|(at, _)| (at + 1).to_string()).collect();
                if same.len() > 1 {
                    let (file, at) = (quoted(&sheet.file), same.join(", "));
                    let told = format!(
                        "{file} has more than one column named {name}: {at}. Rename them in a copy of the file and import the copy."
                    );
                    return Err(Failure::new("ambiguous", told));
                }
                let columns = &mut choices.columns;
                columns.resize(sheet.columns.len(), None);
                for (column, choice) in sheet.columns.iter().zip(columns) {
                    if column.name == *name {
                        *choice = Some(to.clone());
                        found = true;
                    }
                }
            }
            if !found {
                let told = format!("No column named {name}.");
                return Err(Failure::new("not_found", told));
            }
        }
        Ok(!asked.is_empty())
    }

    fn may_fill(&mut self, call: &Call, check: &ImportCheck) -> Result<(), Failure> {
        for sheet in &check.sheets {
            let Some(table) = &sheet.into else {
                continue;
            };
            let database = self.database(table)?.ok_or_else(|| missing("Table"))?;
            let hidden = self.hidden_fields(call.permission, table, &database, &[])?;
            let fills = |field: &FieldId| {
                let mut columns = sheet.columns.iter();
                columns.any(|column| column.to == ColumnTo::Field(field.clone()))
            };
            if let Some(field) = database
                .fields
                .iter()
                .find(|field| hidden.contains(&field.id) && fills(&field.id))
            {
                let told = format!(
                    "The agent's Role does not allow read on what {} links to.",
                    field.name
                );
                return Err(Failure::new("denied", told));
            }
        }
        Ok(())
    }

    pub(crate) fn table_exported(&mut self, call: &Call) -> Answer {
        let table = self.table_id(call)?;
        let database = self.database(&table)?.ok_or_else(|| missing("Table"))?;
        let hidden = self.hidden_fields(call.permission, &table, &database, &[])?;
        let (mut range, _) = self.whole_table(&table)?;
        let (withheld, shown): (Vec<_>, Vec<_>) = database
            .fields
            .into_iter()
            .partition(|field| hidden.contains(&field.id));
        let ids = shown.iter().map(|field| Some(field.id.clone()));
        range.tables[0].fields = ids.collect();
        let names: Vec<String> = shown.into_iter().map(|field| field.name).collect();
        let export = self.export_cells(call.permission, &range, &names)?;
        let mut told = json!({
            "text": export.text,
            "rows": export.rows,
            "fields": export.fields,
        });
        for (key, count) in [("pages_left", export.pages), ("files_left", export.files)] {
            if count > 0 {
                told[key] = json!(count);
            }
        }
        if !withheld.is_empty() {
            let withheld = withheld.iter().map(|field| field.name.as_str());
            told["hidden"] = withheld.collect();
        }
        Ok(told)
    }
}
