use liquid_core::{
    Chart, ChartAxis, ChartEdge, ChartKind, ChartMoves, ChartPoint, ChartProblem, ChartSetup,
    ChartSource, ChartValue, DrawnAt, GroupUnit, Line, LineSetup, LineStyle, MovedCell, MovedRow,
    RowTurn, Value,
};

use super::database::linked;
use super::{Mirror, mirrors, same_fields, same_kinds};
use crate::api::calculation::{BridgeLine, BridgeLineSetup, BridgeLineStyle, BridgeValueKind};
use crate::api::chart::{
    BridgeChart, BridgeChartAxis, BridgeChartEdge, BridgeChartKind, BridgeChartMoves,
    BridgeChartPoint, BridgeChartSetup, BridgeChartValue, BridgeDrawnAt, BridgeMovedCell,
    BridgeMovedRow, BridgeRowTurn,
};
use crate::given::given;

same_kinds! {
    BridgeChartKind = ChartKind { Bar, Line, Pie }
    BridgeRowTurn = RowTurn { Added, Restored, Deleted, Changed }
    BridgeLineStyle = LineStyle { Plain, Heading, Subtotal, Total }
}

same_fields! {
    BridgeLineSetup = LineSetup { label, formula, style }
}

mirrors! {
    (chart: Chart) -> BridgeChart {
        problem: chart.problem.map(|problem| problem.says(true)),
        deleted: chart.problem.and_then(ChartProblem::deleted).map(Into::into),
        setup, source: chart.source_name, points, axis, columns, used_by, drawn_at,
    }
    (at: DrawnAt) -> BridgeDrawnAt { days, last_change }
    (axis: ChartAxis) -> BridgeChartAxis { unit, steps, undated, cut, even }
    (point: ChartPoint) -> BridgeChartPoint { label, value }
    (moves: ChartMoves) -> BridgeChartMoves { rows, more, drawn_at }
    (moved: MovedRow) -> BridgeMovedRow { row, turn, before, after, changes }
    (moved: MovedCell) -> BridgeMovedCell {
        before: linked(moved.before, &moved.links),
        after: linked(moved.after, &moved.links),
        field,
    }
    (line: Line) -> BridgeLine {
        kind: BridgeValueKind::of(&line.value),
        value: line.value.to_string(),
        id, label, formula, style, references,
    }
}

impl BridgeValueKind {
    pub(crate) fn of(value: &Value) -> Self {
        match value {
            Value::Blank => Self::Blank,
            Value::Number(_) => Self::Number,
            Value::Text(_) => Self::Text,
            Value::Bool(_) => Self::Bool,
            Value::Error(_) => Self::Error,
        }
    }
}

fn edge(edge: ChartEdge) -> Option<BridgeChartEdge> {
    let (day, field) = match edge {
        ChartEdge::Open => return None,
        ChartEdge::Day(day) => (Some(day), None),
        ChartEdge::Field(field) => (None, Some(field.mirror())),
    };
    Some(BridgeChartEdge { day, field })
}

fn edge_of(edge: Option<&BridgeChartEdge>) -> Result<ChartEdge, String> {
    match edge.map(|edge| (&edge.day, &edge.field)) {
        None => Ok(ChartEdge::Open),
        Some((Some(day), None)) => Ok(ChartEdge::Day(day.clone())),
        Some((None, Some(field))) => Ok(ChartEdge::Field(given(field, "field")?)),
        Some(_) => Err("a chart starts and ends at one day or one date field".into()),
    }
}

impl Mirror<BridgeChartSetup> for ChartSetup {
    fn mirror(self) -> BridgeChartSetup {
        let (table, page, block, source) = match self.source {
            Some(ChartSource::Table(table)) => (Some(table), None, None, None),
            Some(ChartSource::Calculation { page, block }) => (None, Some(page), Some(block), None),
            Some(ChartSource::Source(source)) => (None, None, None, Some(source)),
            None => (None, None, None, None),
        };
        let (value, field) = match self.value {
            ChartValue::Count => (BridgeChartValue::Count, None),
            ChartValue::Sum(field) => (BridgeChartValue::Sum, Some(field)),
            ChartValue::Average(field) => (BridgeChartValue::Average, Some(field)),
        };
        BridgeChartSetup {
            kind: self.kind.mirror(),
            table: table.mirror(),
            page: page.mirror(),
            block: block.mirror(),
            source: source.mirror(),
            group: self.group.mirror(),
            value,
            field: field.mirror(),
            filters: self.filters.mirror(),
            unit: Some(self.unit.mirror()),
            from: edge(self.from),
            to: edge(self.to),
            over_time: self.over_time,
            even: self.even,
        }
    }
}

impl BridgeChartSetup {
    pub(crate) fn to_core(&self) -> Result<ChartSetup, String> {
        let source = match (&self.table, &self.page, &self.block, &self.source) {
            (Some(table), None, None, None) => Some(ChartSource::Table(given(table, "table")?)),
            (None, Some(page), Some(block), None) => Some(ChartSource::Calculation {
                page: given(page, "page")?,
                block: given(block, "block")?,
            }),
            (None, None, None, Some(source)) => Some(ChartSource::Source(given(source, "source")?)),
            (None, None, None, None) => None,
            _ => return Err("a chart reads one Table, Calculation Block or Source".into()),
        };
        let field = || given(&self.field, "field");
        Ok(ChartSetup {
            kind: self.kind.mirror(),
            source,
            group: given(&self.group, "group")?,
            value: match self.value {
                BridgeChartValue::Count => ChartValue::Count,
                BridgeChartValue::Sum => ChartValue::Sum(field()?),
                BridgeChartValue::Average => ChartValue::Average(field()?),
            },
            filters: super::database::filters(&self.filters)?,
            unit: self.unit.map_or(GroupUnit::default(), Mirror::mirror),
            from: edge_of(self.from.as_ref())?,
            to: edge_of(self.to.as_ref())?,
            over_time: self.over_time,
            even: self.even,
        })
    }
}
