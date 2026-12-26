use std::collections::HashSet;

use crate::clipboard_cells::{Copied, one_change};
use crate::database::valid_date;
use crate::database_query::{civil, civil_from_days, days_from_civil};
use crate::store::Store;
use crate::table_range::{OwnColumn, Shown, own_given, writable};
use crate::{
    Actor, Answers, Cell, CellRange, Error, Field, FieldId, FieldKind, Given, Origin, PasteTarget,
    Pasted, RangeRow, RangeTable, Region, Workspace,
};

pub const MAX_FILL_SHOWN: usize = 500;

#[derive(Clone, Debug)]
pub struct CellFill {
    pub from: CellRange,
    pub onto: Vec<RangeRow>,
    pub added: usize,
    pub up: bool,
    pub repeat: bool,
    pub values: Vec<(FieldId, Cell)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CellsFilled {
    pub continues: bool,
    pub written: Pasted,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FilledCell {
    pub text: String,
    pub cell: Cell,
}

enum Series {
    Repeat,
    Numbers {
        from: f64,
        step: f64,
        decimals: usize,
    },
    Days {
        from: i64,
        step: i64,
    },
    Months {
        from: i64,
        step: i64,
        day: i64,
    },
}

struct Source {
    column: OwnColumn,
    cells: Vec<Given>,
    series: Series,
}

fn decimals(number: f64) -> usize {
    let text = number.to_string();
    text.split_once('.').map_or(0, |(_, places)| places.len())
}

fn rounded(number: f64, decimals: usize) -> f64 {
    format!("{number:.decimals$}").parse().unwrap_or(number)
}

fn even<T: PartialEq>(steps: impl IntoIterator<Item = T>) -> Option<T> {
    let mut steps = steps.into_iter();
    let first = steps.next()?;
    steps.all(|step| step == first).then_some(first)
}

fn month_days(month: i64) -> i64 {
    let first = |month: i64| days_from_civil(month.div_euclid(12), month.rem_euclid(12) + 1, 1);
    first(month + 1) - first(month)
}

impl Series {
    fn of(cells: &[Given]) -> Self {
        let own = |cell: &Given| cell.own.clone();
        let Some(cells) = cells.iter().map(own).collect::<Option<Vec<Cell>>>() else {
            return Self::Repeat;
        };
        let numbers = cells.iter().map(|cell| match cell {
            Cell::Number(number) => Some(*number),
            _ => None,
        });
        if let Some(numbers) = numbers.collect::<Option<Vec<f64>>>() {
            return Self::numbers(&numbers);
        }
        let days = cells.iter().map(|cell| match cell {
            Cell::Date(day) => Some(civil(day)),
            _ => None,
        });
        days.collect::<Option<Vec<_>>>()
            .map_or(Self::Repeat, |days| Self::days(&days))
    }

    fn numbers(numbers: &[f64]) -> Self {
        let decimals = numbers.iter().copied().map(decimals).max().unwrap_or(0);
        let steps = numbers.windows(2);
        let steps = steps.map(|pair| rounded(pair[1] - pair[0], decimals));
        match even(steps) {
            Some(step) if step != 0.0 => Self::Numbers {
                from: numbers[0],
                step,
                decimals,
            },
            _ => Self::Repeat,
        }
    }

    fn days(days: &[(i64, i64, i64)]) -> Self {
        let number = |&(year, month, day): &(i64, i64, i64)| days_from_civil(year, month, day);
        if let [day] = days {
            return Self::Days {
                from: number(day),
                step: 1,
            };
        }
        let month = |&(year, month, _): &(i64, i64, i64)| year * 12 + month - 1;
        let steps = days.windows(2);
        let months = even(steps.map(|pair| month(&pair[1]) - month(&pair[0])));
        let latest = days.iter().map(|day| day.2).max().unwrap_or(1);
        let same_day = |day: &(i64, i64, i64)| day.2 == latest.min(month_days(month(day)));
        if let Some(step) = months.filter(|step| *step != 0)
            && days.iter().all(same_day)
        {
            return Self::Months {
                from: month(&days[0]),
                step,
                day: latest,
            };
        }
        match even(
            days.windows(2)
                .map(|pair| number(&pair[1]) - number(&pair[0])),
        ) {
            Some(step) if step != 0 => Self::Days {
                from: number(&days[0]),
                step,
            },
            _ => Self::Repeat,
        }
    }

    fn at(&self, place: i64) -> Option<Cell> {
        let date = |(year, month, day): (i64, i64, i64)| {
            let day = format!("{year:04}-{month:02}-{day:02}");
            match valid_date(&day) {
                true => Cell::Date(day),
                false => Cell::Empty,
            }
        };
        Some(match self {
            Self::Repeat => return None,
            Self::Numbers {
                from,
                step,
                decimals,
            } => match rounded(step.mul_add(place as f64, *from), *decimals) {
                number if number.is_finite() => Cell::Number(number),
                _ => Cell::Empty,
            },
            Self::Days { from, step } => date(civil_from_days(from + step * place)),
            Self::Months { from, step, day } => {
                let month = from + step * place;
                let day = (*day).min(month_days(month));
                date((month.div_euclid(12), month.rem_euclid(12) + 1, day))
            }
        })
    }
}

impl Source {
    fn given(&self, place: i64, repeat: bool, region: &Region) -> Given {
        match self.series.at(place).filter(|_| !repeat) {
            Some(Cell::Number(number)) => Given::number(number, &self.column.format, region),
            Some(Cell::Date(day)) => Given {
                own: Some(Cell::Date(day.clone())),
                ..Given::text(day)
            },
            Some(_) => Given::default(),
            None => self.cells[place.rem_euclid(self.cells.len() as i64) as usize].clone(),
        }
    }
}

impl CellFill {
    fn distinct(&self) -> Vec<&RangeRow> {
        let mut seen = HashSet::new();
        self.onto.iter().filter(|row| seen.insert(*row)).collect()
    }

    fn count(&self) -> Result<usize, Error> {
        self.from.check()?;
        let count = self.distinct().len().saturating_add(self.added);
        one_change(count, self.from.width())?;
        let new_above = self.up && self.added > 0;
        if self.from.rows.is_empty() || new_above {
            return Err(Error::OutOfRange);
        }
        Ok(count)
    }

    fn place(&self, step: usize) -> i64 {
        match self.up {
            true => -(step as i64) - 1,
            false => (self.from.distinct().len() + step) as i64,
        }
    }
}

impl<S: Store> Workspace<S> {
    pub fn fill_cells(
        &mut self,
        actor: Actor,
        origin: Origin,
        fill: &CellFill,
        region: &Region,
        answers: Option<&Answers>,
    ) -> Result<CellsFilled, Error> {
        let count = fill.count()?;
        if count == 0 {
            return Err(Error::NoChange);
        }
        let sources = self.fill_sources(fill, region)?;
        let first = fill.place(0);
        let step = if fill.up { -1 } else { 1 };
        let places = (0..count as i64).map(|at| first + step * at);
        let given = |place| {
            let sources = sources.iter();
            sources.map(move |it| it.given(place, fill.repeat, region))
        };
        let copied = Copied {
            rows: places.map(|place| given(place).collect()).collect(),
            columns: sources.iter().map(|it| it.column.clone()).collect(),
            named: Some(false),
        };
        let onto: Vec<RangeRow> = fill.distinct().into_iter().cloned().collect();
        let target = PasteTarget {
            height: onto.len().max(1),
            range: CellRange {
                tables: fill.from.tables.clone(),
                rows: onto,
            },
            width: fill.from.width(),
            grows: fill.added > 0,
            fill: fill.values.clone(),
        };
        let continues = sources
            .iter()
            .any(|it| !matches!(it.series, Series::Repeat));
        let written = self.place_cells(actor, origin, copied, &target, region, answers)?;
        Ok(CellsFilled { continues, written })
    }

    pub fn fill_shown(
        &mut self,
        fill: &CellFill,
        region: &Region,
        start: usize,
        limit: usize,
    ) -> Result<Vec<Vec<Option<FilledCell>>>, Error> {
        let end = fill
            .count()?
            .min(start.saturating_add(limit.min(MAX_FILL_SHOWN)));
        let sources = self.fill_sources(fill, region)?;
        let first = fill.place(0);
        let step = if fill.up { -1 } else { 1 };
        let mut writes: Vec<Vec<Option<Field>>> = Vec::with_capacity(fill.from.tables.len());
        for RangeTable { table, fields } in &fill.from.tables {
            let database = self.database(table)?.ok_or(Error::NotFound)?;
            let write = |id: &Option<FieldId>| {
                let field = id.as_ref().and_then(|id| database.field(id).ok());
                field.filter(|field| writable(field.kind)).cloned()
            };
            writes.push(fields.iter().map(write).collect());
        }
        let onto = fill.distinct();
        let mut shown = Vec::with_capacity(end.saturating_sub(start));
        for at in start..end {
            let place = first + step * at as i64;
            let table = onto.get(at).map_or(0, |row| row.table);
            let writes = writes.get(table).ok_or(Error::OutOfRange)?;
            let mut row = Vec::with_capacity(sources.len());
            for (source, field) in sources.iter().zip(writes) {
                let Some(field) = field else {
                    row.push(None);
                    continue;
                };
                let given = source.given(place, fill.repeat, region);
                let cell = self.own_fits(field, &given)?;
                row.push(Some(FilledCell {
                    text: given.text,
                    cell: cell.unwrap_or(Cell::Empty),
                }));
            }
            shown.push(row);
        }
        Ok(shown)
    }

    fn fill_sources(&mut self, fill: &CellFill, region: &Region) -> Result<Vec<Source>, Error> {
        let range = &fill.from;
        let shown = self.range_shown(range, Some(&crate::Permission::Owner))?;
        let rows = range.distinct();
        let mut origins = Vec::with_capacity(rows.len());
        for RangeRow { table, row } in &rows {
            origins.push(match shown[*table].rows[row].outside {
                Some(_) => self.origin_of(&range.tables[*table].table, row)?,
                None => None,
            });
        }
        let sources = (0..range.width()).map(|at| {
            let field = |table: usize| -> Option<&Field> {
                let Shown { database, .. } = &shown[table];
                database
                    .field(range.tables[table].fields[at].as_ref()?)
                    .ok()
            };
            let first = field(rows[0].table);
            let column = OwnColumn::of(first, None);
            let cells = rows
                .iter()
                .zip(&origins)
                .map(|(RangeRow { table, row }, outside)| {
                    let Some(field) = field(*table) else {
                        return Given::default();
                    };
                    Given {
                        outside: outside.clone(),
                        ..own_given(field, &shown[*table].rows[row], region)
                    }
                });
            let cells: Vec<Given> = cells.collect();
            let alike = rows.iter().all(|row| {
                field(row.table).is_some_and(|field| {
                    field.kind == column.kind && field.format.style == column.format.style
                })
            });
            Source {
                series: match column.kind {
                    FieldKind::Number | FieldKind::Date if alike => Series::of(&cells),
                    _ => Series::Repeat,
                },
                column,
                cells,
            }
        });
        Ok(sources.collect())
    }
}
