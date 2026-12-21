use liquid_core::{
    Chart, ChartKind, ChartPoint, ChartSetup, ChartSource, ChartValue, Line, LineSetup, LineStyle,
    Value,
};

use super::{Mirror, mirrors, same_fields, same_kinds};
use crate::api::calculation::{BridgeLine, BridgeLineSetup, BridgeLineStyle, BridgeValueKind};
use crate::api::chart::{
    BridgeChart, BridgeChartKind, BridgeChartPoint, BridgeChartSetup, BridgeChartValue,
};
use crate::given::given;

same_kinds! {
    BridgeChartKind = ChartKind { Bar, Line, Pie }
    BridgeLineStyle = LineStyle { Plain, Heading, Subtotal, Total }
}

same_fields! {
    BridgeLineSetup = LineSetup { label, formula, style }
}

mirrors! {
    (chart: Chart) -> BridgeChart {
        setup, source: chart.source_name, points, columns, used_by,
    }
    (point: ChartPoint) -> BridgeChartPoint { label, value }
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
        })
    }
}
