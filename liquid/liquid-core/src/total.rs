use serde::{Deserialize, Serialize};

use crate::database::{Database, ID_BYTES};
use crate::database_query::{QueryRow, is_formula};
use crate::mean::mean;
use crate::{
    Cell, Failure, Field, FieldId, FieldKind, Formula, Operand, Reference, Resolve, Value,
    calculation,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Total {
    Sum,
    Average,
    Count,
    Min,
    Max,
    Empty,
    Filled,
    Formula(String),
}

impl Total {
    pub(crate) fn numeric(&self) -> bool {
        matches!(self, Self::Sum | Self::Average | Self::Min | Self::Max)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldTotal {
    pub field: FieldId,
    pub total: Total,
}

pub(crate) type Totalled = Vec<(FieldId, Value)>;

#[cfg(test)]
thread_local! {
    pub(crate) static SUMMED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) fn fields(totals: &[FieldTotal]) -> Vec<FieldId> {
    let mut fields = Vec::new();
    for FieldTotal { field, total } in totals {
        match total {
            Total::Formula(formula) => {
                if let Ok(formula) = Formula::parse(formula) {
                    fields.extend(formula.references().filter_map(|found| match found.ids() {
                        [id] => Some(FieldId::stored(id)),
                        _ => None,
                    }));
                }
            }
            _ => fields.push(field.clone()),
        }
    }
    fields
}

pub(crate) fn links<'a>(
    database: &'a Database,
    totals: &'a [FieldTotal],
) -> impl Iterator<Item = &'a Field> {
    totals
        .iter()
        .filter(|asked| matches!(asked.total, Total::Empty | Total::Filled))
        .filter_map(|asked| database.field(&asked.field).ok())
        .filter(|field| field.kind == FieldKind::Link)
}

pub(crate) fn over_formula(database: &Database, totals: &[FieldTotal]) -> bool {
    fields(totals)
        .iter()
        .any(|field| is_formula(database, field))
}

pub(crate) fn memory((_, value): &(FieldId, Value)) -> usize {
    let text = match value {
        Value::Text(text) => text.len(),
        _ => 0,
    };
    size_of::<(FieldId, Value)>() + ID_BYTES + text
}

pub(crate) fn compute<R: QueryRow>(
    rows: &[R],
    fields: &[Field],
    totals: &[FieldTotal],
) -> Totalled {
    #[cfg(test)]
    SUMMED.set(SUMMED.get() + rows.len() * totals.len());
    totals
        .iter()
        .map(|FieldTotal { field, total }| {
            let shown = match total {
                Total::Formula(formula) => match Formula::parse(formula) {
                    Ok(parsed) => parsed.evaluate(&mut Column { rows, fields }),
                    Err(_) => Value::Error(Failure::Name),
                },
                total => summary(rows, fields.iter().find(|known| known.id == *field), total),
            };
            (field.clone(), shown)
        })
        .collect()
}

fn summary<R: QueryRow>(rows: &[R], field: Option<&Field>, total: &Total) -> Value {
    let numbers = rows.iter().filter_map(|row| row.number(&field?.id));
    let n = match total {
        Total::Count => rows.len() as f64,
        Total::Empty | Total::Filled => rows
            .iter()
            .filter(|row| {
                let empty = field.is_none_or(|field| match row.stored(&field.id) {
                    Some(cell) => matches!(cell, Cell::Empty),
                    None => matches!(row.computed(&field.id), None | Some(Value::Blank)),
                });
                empty == matches!(total, Total::Empty)
            })
            .count() as f64,
        _ if numbers.clone().next().is_none() => return Value::Blank,
        Total::Sum => numbers.sum(),
        Total::Average => mean(numbers),
        Total::Min => numbers.fold(f64::INFINITY, f64::min),
        Total::Max => numbers.fold(f64::NEG_INFINITY, f64::max),
        Total::Formula(_) => return Value::Blank,
    };
    if n.is_finite() {
        Value::Number(n)
    } else {
        Value::Error(Failure::Num)
    }
}

struct Column<'a, R> {
    rows: &'a [R],
    fields: &'a [Field],
}

impl<R: QueryRow> Resolve for Column<'_, R> {
    fn resolve(&mut self, reference: &Reference) -> Operand {
        let [id] = reference.ids() else {
            return Operand::Value(Value::Error(Failure::Ref));
        };
        match self.fields.iter().find(|field| field.id.as_str() == id) {
            Some(field) => Operand::Range(
                self.rows
                    .iter()
                    .map(|row| match field.kind {
                        FieldKind::Formula => {
                            row.computed(&field.id).cloned().unwrap_or(Value::Blank)
                        }
                        _ => calculation::value_of(row.stored(&field.id), field),
                    })
                    .collect(),
            ),
            None => Operand::Value(Value::Error(Failure::Ref)),
        }
    }
}
