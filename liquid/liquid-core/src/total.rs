use serde::{Deserialize, Serialize};

use crate::{
    Cell, Failure, Field, FieldId, FieldKind, Formula, Operand, Reference, Resolve, Row, Value,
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

pub(crate) fn compute(
    rows: &[Row],
    fields: &[Field],
    totals: &[FieldTotal],
) -> Vec<(FieldId, Value)> {
    totals
        .iter()
        .map(|FieldTotal { field, total }| {
            let shown = match total {
                Total::Formula(formula) => match Formula::parse(formula) {
                    Ok(parsed) => parsed.evaluate(&mut Column { rows, fields }),
                    Err(_) => Value::Error(Failure::Name),
                },
                total => summary(rows, field, total),
            };
            (field.clone(), shown)
        })
        .collect()
}

fn summary(rows: &[Row], field: &FieldId, total: &Total) -> Value {
    let numbers = rows.iter().filter_map(|row| row.number(field));
    let n = match total {
        Total::Count => rows.len() as f64,
        Total::Empty | Total::Filled => rows
            .iter()
            .filter(|row| {
                let empty = match row.cell(field) {
                    Some(cell) => matches!(cell, Cell::Empty),
                    None => matches!(row.computed(field), None | Some(Value::Blank)),
                };
                empty == matches!(total, Total::Empty)
            })
            .count() as f64,
        _ if numbers.clone().next().is_none() => return Value::Blank,
        Total::Sum => numbers.sum(),
        Total::Average => {
            let count = numbers.clone().count() as f64;
            numbers.map(|n| n / count).sum()
        }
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

struct Column<'a> {
    rows: &'a [Row],
    fields: &'a [Field],
}

impl Resolve for Column<'_> {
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
                        _ => calculation::value_of(row.cell(&field.id), field),
                    })
                    .collect(),
            ),
            None => Operand::Value(Value::Error(Failure::Ref)),
        }
    }
}
