use serde::{Deserialize, Serialize};

use crate::chart::{ChartPoint, ChartSetup, ChartSource};
use crate::chart_problem::{ChartProblem, Order};
use crate::chart_sum::Found;
use crate::database::valid_date;
use crate::database_query::{civil, civil_from_days, days_from_civil};
use crate::store::Store;
use crate::{Cell, Error, FieldId, FieldKind, GroupUnit, PageId, Row, Used, Workspace};

pub const MAX_CHART_STEPS: usize = 400;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChartEdge {
    #[default]
    Open,
    Day(String),
    Field(FieldId),
}

impl ChartEdge {
    pub(crate) fn is_open(&self) -> bool {
        *self == Self::Open
    }

    pub(crate) fn field(&self) -> Option<&FieldId> {
        match self {
            Self::Field(field) => Some(field),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChartAxis {
    pub unit: GroupUnit,
    pub steps: Vec<String>,
    pub undated: usize,
    pub cut: bool,
    total: usize,
    pub even: Option<f64>,
}

impl ChartAxis {
    pub(crate) fn overflow(&self, source: &ChartSource) -> Option<ChartProblem> {
        self.cut
            .then(|| ChartProblem::overflow(source, Order::Latest, self.steps.len(), self.total))
    }
}

pub(crate) fn day_of(date: &str) -> i64 {
    let (year, month, day) = civil(date);
    days_from_civil(year, month, day)
}

pub(crate) fn date_of(day: i64) -> String {
    let (year, month, day) = civil_from_days(day);
    format!("{year:04}-{month:02}-{day:02}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stride {
    pub(crate) unit: GroupUnit,
    pub(crate) week_begins: i64,
}

impl Stride {
    pub(crate) fn first_day(self, day: i64) -> i64 {
        match self.unit {
            GroupUnit::Day => day,
            GroupUnit::Week => day - (day + 3 - self.week_begins).rem_euclid(7),
            GroupUnit::Month => {
                let (year, month, _) = civil_from_days(day);
                days_from_civil(year, month, 1)
            }
        }
    }

    pub(crate) fn next(self, start: i64) -> i64 {
        match self.unit {
            GroupUnit::Day => start + 1,
            GroupUnit::Week => start + 7,
            GroupUnit::Month => self.first_day(start + 31),
        }
    }

    pub(crate) fn start(self, date: &str) -> String {
        date_of(self.first_day(day_of(date)))
    }
}

pub(crate) struct Steps {
    pub(crate) starts: Vec<i64>,
    total: usize,
}

impl Steps {
    pub(crate) fn between(stride: Stride, first: i64, last: i64) -> Self {
        let month = |day| {
            let (year, month, _) = civil_from_days(day);
            12 * year + month
        };
        let mut at = stride.first_day(last);
        let total = if first > last {
            0
        } else {
            let first = stride.first_day(first);
            1 + match stride.unit {
                GroupUnit::Day => at - first,
                GroupUnit::Week => (at - first) / 7,
                GroupUnit::Month => month(at) - month(first),
            } as usize
        };
        let mut starts = Vec::with_capacity(total.min(MAX_CHART_STEPS));
        for _ in 0..total.min(MAX_CHART_STEPS) {
            starts.push(at);
            at = stride.first_day(at - 1);
        }
        starts.reverse();
        Self { starts, total }
    }

    pub(crate) fn at(&self, stride: Stride, day: i64) -> Option<usize> {
        self.starts.binary_search(&stride.first_day(day)).ok()
    }

    pub(crate) fn axis(&self, unit: GroupUnit, undated: usize) -> ChartAxis {
        ChartAxis {
            unit,
            steps: self.starts.iter().map(|start| date_of(*start)).collect(),
            undated,
            cut: self.total > self.starts.len(),
            total: self.total,
            even: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Edges {
    pub(crate) from: Option<i64>,
    pub(crate) to: Option<i64>,
}

pub(crate) fn check<S: Store>(
    workspace: &mut Workspace<S>,
    page: &PageId,
    setup: &ChartSetup,
    before: &ChartSetup,
) -> Result<(), Error> {
    for (edge, before) in [(&setup.from, &before.from), (&setup.to, &before.to)] {
        if edge == before {
            continue;
        }
        let fits = match edge {
            ChartEdge::Open => true,
            ChartEdge::Day(date) => valid_date(date),
            ChartEdge::Field(field) => match workspace.row_of(page)? {
                None => false,
                Some((table, _)) => workspace
                    .table_fields(&table)?
                    .iter()
                    .any(|known| known.id == *field && known.kind == FieldKind::Date),
            },
        };
        if !fits {
            return Err(Error::WrongKind);
        }
    }
    Ok(())
}

pub(crate) fn available<S: Store>(
    workspace: &mut Workspace<S>,
    page: &PageId,
    setup: &ChartSetup,
    uses: &mut Vec<Used>,
) -> Result<bool, Error> {
    let fields = [setup.from.field(), setup.to.field()];
    if fields == [None, None] {
        return Ok(true);
    }
    let Some((table, _)) = workspace.row_of(page)? else {
        return Ok(false);
    };
    let known = workspace.table_fields(&table)?;
    uses.push(Used::Table(table));
    Ok(fields
        .into_iter()
        .flatten()
        .all(|id| known.iter().any(|field| field.id == *id)))
}

pub(crate) fn edges<S: Store>(
    workspace: &mut Workspace<S>,
    page: &PageId,
    setup: &ChartSetup,
    uses: &mut Vec<Used>,
) -> Result<Edges, Error> {
    let mut row = None;
    if setup.from.field().or(setup.to.field()).is_some()
        && let Some((table, id)) = workspace.row_of(page)?
    {
        row = workspace.one_row(&table, &id)?.rows.pop();
        uses.push(Used::Table(table));
    }
    let day = |edge: &ChartEdge| match edge {
        ChartEdge::Open => None,
        ChartEdge::Day(date) => Some(day_of(date)),
        ChartEdge::Field(field) => match row.as_ref()?.cell(field)? {
            Cell::Date(date) => Some(day_of(date)),
            _ => None,
        },
    };
    Ok(Edges {
        from: day(&setup.from),
        to: day(&setup.to),
    })
}

pub(crate) fn by_date(
    rows: &[Row],
    field: &FieldId,
    setup: &ChartSetup,
    edges: Edges,
    stride: Stride,
) -> (Vec<ChartPoint>, ChartAxis) {
    let day = |row: &Row| match row.cell(field) {
        Some(Cell::Date(date)) => Some(day_of(date)),
        _ => None,
    };
    let inside = |day: &i64| {
        edges.from.is_none_or(|from| from <= *day) && edges.to.is_none_or(|to| *day <= to)
    };
    let dated: Vec<(i64, &Row)> = rows
        .iter()
        .filter_map(|row| Some((day(row).filter(inside)?, row)))
        .collect();
    let undated = rows.iter().filter(|row| day(row).is_none()).count();
    let days = dated.iter().map(|(day, _)| *day);
    let first = edges.from.or(days.clone().min()).or(edges.to);
    let last = edges.to.or(days.max()).or(edges.from);
    let steps = match first.zip(last) {
        Some((first, last)) => Steps::between(stride, first, last),
        None => Steps {
            starts: Vec::new(),
            total: 0,
        },
    };
    let mut found = vec![Found::default(); steps.starts.len()];
    let value = setup.value.field();
    for (day, row) in dated {
        let number = value.map_or(Some(1.0), |field| row.number(field));
        if let (Some(at), Some(number)) = (steps.at(stride, day), number) {
            found[at].add(number);
        }
    }
    let points = found
        .iter()
        .zip(&steps.starts)
        .filter_map(|(step, start)| {
            Some(ChartPoint {
                label: date_of(*start),
                value: step.value(&setup.value)?,
            })
        })
        .collect();
    (points, steps.axis(setup.unit, undated))
}
