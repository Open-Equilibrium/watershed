use liquid_channel::Failure;
use serde_json::{Value, json};

use crate::cli::{Answer, Call, answer, missing, pick, usage};
use crate::cli_table::field_named;
use crate::database::Database;
use crate::row_move::RowAt;
use crate::store::Store;
use crate::{BlockId, FieldId, FieldMove, Mutation, RowId, Workspace};

fn choose(matching: &mut [(FieldId, FieldMove)], field: &FieldId, how: FieldMove) -> bool {
    let known = matching.iter_mut().find(|(known, _)| known == field);
    known.map(|(_, known)| *known = how).is_some()
}

fn described(source: &Database, target: &Database, fields: &[(FieldId, FieldMove)]) -> Vec<Value> {
    let name = |database: &Database, field| {
        let found = database.field(field);
        found.map_or_else(|_| String::new(), |field| field.name.clone())
    };
    let described = fields.iter().map(|(field, how)| {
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
    described.collect()
}

impl<S: Store> Workspace<S> {
    fn row_to_move(&mut self, call: &Call, given: &str) -> Result<RowAt, Failure> {
        let page = self
            .page_of_row(call, given)?
            .ok_or_else(|| missing("row"))?;
        self.row_of(&page)?.ok_or_else(|| missing("row"))
    }

    fn rows_to_move(&mut self, call: &Call) -> Result<(BlockId, Vec<RowId>), Failure> {
        let mut from: Option<BlockId> = None;
        let mut rows = Vec::new();
        for given in call.strings("row")? {
            let (table, row) = self.row_to_move(call, given)?;
            if from.get_or_insert_with(|| table.clone()) != &table {
                return Err(usage("The rows of one move are all in one Table."));
            }
            if !rows.contains(&row) {
                rows.push(row);
            }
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
        for (name, how) in chosen {
            let field = field_named(&source, name)?;
            if let FieldMove::Into { field: into, .. } = &how {
                for (known, how) in &mut fields {
                    let taken = matches!(how, FieldMove::Into { field, .. } if field == into);
                    if taken && *known != field.id {
                        *how = FieldMove::Page;
                    }
                }
            }
            if !choose(&mut fields, &field.id, how) {
                return Err(usage(format!("{} is not carried by a move.", field.name)));
            }
        }
        let apart = call.is_set("without-history")?;
        if call.is_set("dry-run")? {
            return Ok(json!({
                "from": source.name,
                "to": target.name,
                "rows": rows.iter().map(ToString::to_string).collect::<Vec<_>>(),
                "fields": described(&source, &target, &fields),
                "another_area": self.live_table_area(&from)? != self.live_table_area(&to)?,
            }));
        }
        let moving = Mutation::MoveRows {
            from,
            rows,
            to,
            fields,
            apart,
        };
        Ok(answer(&self.write_as(call, moving)?))
    }
}
