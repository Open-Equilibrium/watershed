use serde::{Deserialize, Serialize};

use crate::database::{Database, ID_BYTES};
use crate::database_query::{Match, QueryRow, fulfils, is_formula};
use crate::mean::mean;
use crate::{
    Failure, Field, FieldId, FieldKind, Formula, Operand, Reference, Resolve, Value, calculation,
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

pub(crate) fn formula_links<'a>(database: &'a Database, totals: &[FieldTotal]) -> Vec<&'a Field> {
    totals
        .iter()
        .filter(|asked| matches!(asked.total, Total::Formula(_)))
        .flat_map(|asked| fields(std::slice::from_ref(asked)))
        .filter_map(|id| database.field(&id).ok())
        .filter(|field| field.kind == FieldKind::Link)
        .collect()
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
    totals
        .iter()
        .map(|FieldTotal { field, total }| {
            let shown = match total {
                Total::Formula(formula) => match Formula::parse(formula) {
                    Ok(parsed) => parsed.evaluate(&mut Column { rows, fields }),
                    Err(_) => Value::Error(Failure::Name),
                },
                total => {
                    let field = fields.iter().find(|known| known.id == *field);
                    let numbers = rows.iter().filter_map(|row| row.number(&field?.id));
                    summary(total, rows.len(), numbers, |wanted| {
                        rows.iter()
                            .filter(|row| {
                                field.map_or(wanted == Match::Empty, |field| {
                                    fulfils(*row, field, &wanted, None, false)
                                })
                            })
                            .count()
                    })
                }
            };
            (field.clone(), shown)
        })
        .collect()
}

pub(crate) fn summary(
    total: &Total,
    count: usize,
    numbers: impl Iterator<Item = f64> + Clone,
    matching: impl FnOnce(Match) -> usize,
) -> Value {
    let n = match total {
        Total::Count => count as f64,
        Total::Empty => matching(Match::Empty) as f64,
        Total::Filled => matching(Match::NotEmpty) as f64,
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
                        FieldKind::Link => {
                            let names: Vec<_> = row
                                .linked(&field.id)
                                .iter()
                                .filter(|row| row.moved.is_none())
                                .map(|row| row.name.as_str())
                                .collect();
                            calculation::link_text(field, names.into_iter())
                        }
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
