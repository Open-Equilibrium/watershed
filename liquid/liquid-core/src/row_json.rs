use serde_json::{Map, Value, json};

use crate::database::{Database, Field};
use crate::{Cell, FieldId, Row, RowId};

pub(crate) fn row_fields(
    database: &Database,
    row: &Row,
    hidden: &[FieldId],
) -> (Map<String, Value>, Vec<String>) {
    let mut fields = Map::new();
    let mut withheld = Vec::new();
    for field in &database.fields {
        let value = if hidden.contains(&field.id) {
            withheld.push(field.name.clone());
            Value::Null
        } else {
            field_json(field, row)
        };
        fields.insert(field.name.clone(), value);
    }
    (fields, withheld)
}

pub(crate) fn empty_json(field: &Field) -> Value {
    if field.several {
        json!([])
    } else {
        Value::Null
    }
}

pub(crate) fn field_json(field: &Field, row: &Row) -> Value {
    match row.computed(&field.id) {
        Some(value) => value_json(value),
        None => row
            .cell(&field.id)
            .map_or_else(|| empty_json(field), |cell| cell_json(field, cell)),
    }
}

pub(crate) fn cell_json(field: &Field, cell: &Cell) -> Value {
    match cell {
        Cell::Empty => Value::Null,
        Cell::Text(text) | Cell::Date(text) => json!(text),
        Cell::Number(number) => json!(number),
        Cell::Checkbox(checked) => json!(checked),
        Cell::Select(option) => field
            .options
            .iter()
            .find(|known| known.id == *option)
            .map_or(Value::Null, |known| json!(known.name)),
        Cell::Options(options) => json!(field.names_of(options).collect::<Vec<_>>()),
        Cell::Files(files) => json!(
            files
                .iter()
                .map(|file| file.name.as_str())
                .collect::<Vec<_>>()
        ),
        Cell::Agent(worker) => json!(worker.label()),
        Cell::Id(id) => json!(id.number.map(|_| id.to_string())),
        Cell::Links(rows) => json!(rows.iter().map(RowId::as_str).collect::<Vec<_>>()),
    }
}

pub(crate) fn value_json(value: &crate::Value) -> Value {
    match value {
        crate::Value::Blank => Value::Null,
        crate::Value::Number(number) => json!(crate::formula::round15(*number)),
        crate::Value::Text(text) => json!(text),
        crate::Value::Bool(checked) => json!(checked),
        crate::Value::Error(_) => json!(value.to_string()),
    }
}
