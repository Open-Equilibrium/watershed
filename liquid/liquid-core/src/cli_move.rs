use std::collections::HashSet;

use liquid_channel::Failure;
use serde_json::{Value, json};

use crate::cli::{Answer, Call, answer, missing, pick, usage};
use crate::cli_table::field_named;
use crate::database::Database;
use crate::row_move::{MAX_MOVED_ROWS, RowAt, fits};
use crate::store::Store;
use crate::{BlockId, FieldId, FieldMove, Mutation, RowId, Workspace};

fn described(
    (source, target): (&Database, &Database),
    fields: &[(FieldId, FieldMove)],
    (title, left): (usize, Vec<usize>),
) -> Vec<Value> {
    let name = |database: &Database, field| {
        let found = database.field(field);
        found.map_or_else(|_| String::new(), |field| field.name.clone())
    };
    let first = |database: &Database| database.title().map(|title| title.name.clone());
    let title_goes = json!({"field": first(source), "goes": "field", "to": first(target)});
    let goes = fields.iter().map(|(field, how)| {
        let from = name(source, field);
        match how {
            FieldMove::Into { field, .. } => {
                json!({"field": from, "goes": "field", "to": name(target, field)})
            }
            FieldMove::Add => json!({"field": from, "goes": "new_field", "to": from}),
            FieldMove::Page => json!({"field": from, "goes": "page"}),
            FieldMove::LeaveOut => json!({"field": from, "goes": "left_out"}),
        }
    });
    let goes = std::iter::once(title_goes).chain(goes);
    let left = std::iter::once(title).chain(left);
    goes.zip(left)
        .map(|(mut goes, left)| {
            if left > 0 {
                goes["rows_into_page"] = json!(left);
            }
            goes
        })
        .collect()
}

fn few_enough(rows: usize) -> Result<(), Failure> {
    if rows > MAX_MOVED_ROWS {
        let told = format!("One move takes at most {MAX_MOVED_ROWS} rows.");
        return Err(Failure::limit("limit", told, MAX_MOVED_ROWS, None));
    }
    Ok(())
}

impl<S: Store> Workspace<S> {
    pub(crate) fn row_to_move(&mut self, call: &Call, given: &str) -> Result<RowAt, Failure> {
        let page = self
            .page_of_row(call, given)?
            .ok_or_else(|| missing("row"))?;
        self.row_of(&page)?.ok_or_else(|| missing("row"))
    }

    fn rows_to_move(&mut self, call: &Call) -> Result<(BlockId, Vec<RowId>), Failure> {
        let given = call.strings("row")?;
        few_enough(given.len())?;
        let mut from: Option<BlockId> = None;
        let mut rows = Vec::new();
        let mut seen = HashSet::new();
        for given in given {
            let known = match (&from, RowId::parse(given)) {
                (Some(from), Some(row)) => {
                    let (_, index) = self.table_index(from)?;
                    index.at(&row).is_some().then(|| (from.clone(), row))
                }
                _ => None,
            };
            let (table, row) = match known {
                Some(known) => known,
                None => self.row_to_move(call, given)?,
            };
            if from.get_or_insert_with(|| table.clone()) != &table {
                return Err(usage("The rows of one move are all in one Table."));
            }
            if !seen.insert(row.clone()) {
                return Err(usage(format!("The row {given} is named twice.")));
            }
            rows.push(row);
        }
        let from = from.ok_or_else(|| usage("The argument row is missing."))?;
        Ok((from, rows))
    }

    pub(crate) fn row_move(&mut self, call: &mut Call) -> Answer {
        let (from, rows) = self.rows_to_move(call)?;
        let given = call.required("to")?;
        let tables = self.readable_tables(call)?.into_iter();
        let to = pick(
            given,
            "Table",
            tables.map(|table| (table.id, table.name)).collect(),
        )?;
        let source = self.database(&from)?.ok_or_else(|| missing("Table"))?;
        let target = self.database(&to)?.ok_or_else(|| missing("Table"))?;
        let mut fields = self.move_matching(&from, &rows, &to)?;
        let mut chosen = Vec::new();
        for pair in call.strings("map")? {
            let (one, other) = pair
                .split_once('=')
                .ok_or_else(|| usage(format!("{pair} is not =-separated")))?;
            let into = field_named(&target, other)?.id.clone();
            let known = fields.iter().find_map(|(_, how)| match how {
                FieldMove::Into { field, options } if *field == into => Some(options.clone()),
                _ => None,
            });
            let how = FieldMove::Into {
                field: into,
                options: known.unwrap_or_default(),
            };
            chosen.push((one, how));
        }
        for (flag, how) in [
            ("add", FieldMove::Add),
            ("page", FieldMove::Page),
            ("leave-out", FieldMove::LeaveOut),
        ] {
            let named = call.strings(flag)?.into_iter();
            chosen.extend(named.map(|name| (name, how.clone())));
        }
        let mut named: HashSet<FieldId> = HashSet::new();
        let mut taken: HashSet<FieldId> = HashSet::new();
        for (name, how) in chosen {
            let field = field_named(&source, name)?;
            if !named.insert(field.id.clone()) {
                return Err(usage(format!("{} is told to go two ways.", field.name)));
            }
            if let FieldMove::Into { field: into, .. } = &how {
                let into_field = target.field(into)?;
                if !taken.insert(into.clone()) {
                    let told = format!("Two fields are told to go into {}.", into_field.name);
                    return Err(usage(told));
                }
                if !fits(field, into_field) {
                    let told = format!("{} does not fit into {}.", field.name, into_field.name);
                    return Err(usage(told));
                }
                for (known, how) in &mut fields {
                    let taken = matches!(how, FieldMove::Into { field, .. } if field == into);
                    if taken && *known != field.id {
                        *how = FieldMove::Page;
                    }
                }
            }
            let known = fields.iter_mut().find(|(known, _)| *known == field.id);
            let (_, known) =
                known.ok_or_else(|| usage(format!("{} is not carried by a move.", field.name)))?;
            *known = how;
        }
        let apart = call.is_set("without-history")?;
        self.check_move((&from, &rows), &to)?;
        let closes = self.goes_apart(&from, &to, apart)?;
        self.refuse_starting(call.permission, &from, &rows, closes)?;
        let moving = Mutation::MoveRows {
            from: from.clone(),
            rows: rows.clone(),
            to: to.clone(),
            fields: fields.clone(),
            apart,
        };
        if !call.is_set("dry-run")? {
            return Ok(answer(&self.write_as(call, moving)?));
        }
        self.gate(call.permission, &moving)?;
        let tables = (&source, &target);
        let left = self.left_by_move((&from, &rows), tables, &fields)?;
        Ok(json!({
            "from": source.name,
            "to": target.name,
            "rows": rows.iter().map(ToString::to_string).collect::<Vec<_>>(),
            "fields": described(tables, &fields, left),
            "another_area": self.live_table_area(&from)? != self.live_table_area(&to)?,
        }))
    }
}
