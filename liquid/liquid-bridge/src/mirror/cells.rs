use liquid_core::{
    Answers, CellFill, CellRange, Clipboard, FilledCell, MadeTable, PasteAnswer, PasteMisfit,
    PasteQuestion, PasteReport, PasteTarget, Pasted, RangeRow, RangeSummary, RangeTable, Region,
};

use super::{Mirror, mirrors, same_fields};
use crate::api::cells::{
    BridgeAnswers, BridgeCellFill, BridgeCellRange, BridgeClipboard, BridgeFilledCell,
    BridgeLinkedCount, BridgeMadeTable, BridgeNamedRow, BridgePasteAnswer, BridgePasteAnswerKind,
    BridgePasteAsked, BridgePasteMisfit, BridgePasteQuestion, BridgePasteReport, BridgePasteTarget,
    BridgePastedCells, BridgeRangeRow, BridgeRangeSummary, BridgeRegion,
};
use crate::api::database::BridgeFieldCell;
use crate::given::{each, given, units};

same_fields! {
    BridgeClipboard = Clipboard { text, html, own }
}

mirrors! {
    (region: BridgeRegion) -> Region {
        decimal: region.decimal.chars().next().unwrap_or('.'),
        group: region.group.chars().next().unwrap_or(','),
        day_first, currency, language, months,
    }
    (cell: FilledCell) -> BridgeFilledCell { text, cell }
    (made: MadeTable) -> BridgeMadeTable { applied, rows }
    (report: PasteReport) -> BridgePasteReport {
        linked: report
            .linked
            .into_iter()
            .map(|(table, rows)| BridgeLinkedCount { table, rows: rows.mirror() })
            .collect(),
        applied, rows, columns, changed, added, fields, options, names_skipped, columns_left, rows_left,
    }
    (summary: RangeSummary) -> BridgeRangeSummary {
        format: summary.format.and_then(Mirror::mirror),
        cells, sum, average,
    }
}

impl Mirror<BridgePastedCells> for Pasted {
    fn mirror(self) -> BridgePastedCells {
        let (asked, report) = match self {
            Self::Asked {
                asked,
                questions,
                rows,
                columns,
                fitting,
            } => {
                let asked = BridgePasteAsked {
                    asked,
                    questions: questions.mirror(),
                    rows: rows.mirror(),
                    columns: columns.mirror(),
                    fitting: fitting.mirror(),
                };
                (Some(asked), None)
            }
            Self::Written(report) => (None, Some(report.mirror())),
        };
        BridgePastedCells {
            asked,
            report,
            continues: false,
        }
    }
}

impl Mirror<BridgePasteQuestion> for PasteQuestion {
    fn mirror(self) -> BridgePasteQuestion {
        let may_add = matches!(self.problem, PasteMisfit::Missing { may_add: true, .. });
        let (problem, table) = misfit(&self.problem);
        let rows = match self.problem {
            PasteMisfit::Several { rows, .. } => rows,
            _ => Vec::new(),
        };
        let rows = rows.into_iter().map(|(row, name)| BridgeNamedRow {
            row: row.mirror(),
            name,
        });
        BridgePasteQuestion {
            field: self.field,
            problem,
            table,
            may_add,
            rows: rows.collect(),
            count: self.count.mirror(),
            examples: self.examples,
            as_text: self.as_text,
        }
    }
}

pub(super) fn misfit(misfit: &PasteMisfit) -> (BridgePasteMisfit, Option<String>) {
    let plain = |problem| (problem, None);
    match misfit {
        PasteMisfit::NoNumber => plain(BridgePasteMisfit::NoNumber),
        PasteMisfit::OtherCurrency => plain(BridgePasteMisfit::OtherCurrency),
        PasteMisfit::NoDate => plain(BridgePasteMisfit::NoDate),
        PasteMisfit::NoCheck => plain(BridgePasteMisfit::NoCheck),
        PasteMisfit::TooManyOptions => plain(BridgePasteMisfit::TooManyOptions),
        PasteMisfit::TooManyValues => plain(BridgePasteMisfit::TooManyValues),
        PasteMisfit::FromOutside => plain(BridgePasteMisfit::FromOutside),
        PasteMisfit::NoTable => plain(BridgePasteMisfit::NoTable),
        PasteMisfit::NoFile => plain(BridgePasteMisfit::NoFile),
        PasteMisfit::Missing { table, .. } => (BridgePasteMisfit::Missing, Some(table.clone())),
        PasteMisfit::Several { table, .. } => (BridgePasteMisfit::Several, Some(table.clone())),
    }
}

fn rows(rows: &[BridgeRangeRow]) -> Result<Vec<RangeRow>, String> {
    each(rows, |row| {
        Ok(RangeRow {
            table: units(row.table, "table")?,
            row: given(&row.row, "row")?,
        })
    })
}

fn values(
    cells: &[BridgeFieldCell],
) -> Result<Vec<(liquid_core::FieldId, liquid_core::Cell)>, String> {
    each(cells, |cell| {
        Ok((given(&cell.field, "field")?, cell.value.to_core()?))
    })
}

impl BridgeCellRange {
    pub(crate) fn to_core(&self) -> Result<CellRange, String> {
        Ok(CellRange {
            tables: each(&self.tables, |table| {
                Ok(RangeTable {
                    table: given(&table.table, "table")?,
                    fields: each(&table.fields, |field| given(field, "field"))?,
                })
            })?,
            rows: rows(&self.rows)?,
        })
    }
}

impl BridgePasteTarget {
    pub(crate) fn to_core(&self) -> Result<PasteTarget, String> {
        Ok(PasteTarget {
            range: self.range.to_core()?,
            height: units(self.height, "height")?,
            width: units(self.width, "width")?,
            grows: self.grows,
            fill: values(&self.fill)?,
        })
    }
}

impl BridgeAnswers {
    pub(crate) fn to_core(&self) -> Result<Answers, String> {
        let answer = |answer: &BridgePasteAnswer| {
            Ok(match answer.kind {
                BridgePasteAnswerKind::Empty => PasteAnswer::Empty,
                BridgePasteAnswerKind::AsText => PasteAnswer::AsText,
                BridgePasteAnswerKind::AddRows => PasteAnswer::AddRows,
                BridgePasteAnswerKind::Row => PasteAnswer::Row(given(&answer.row, "row")?),
            })
        };
        Ok(Answers {
            asked: self.asked.clone(),
            answers: each(&self.answers, answer)?,
        })
    }
}

impl BridgeCellFill {
    pub(crate) fn to_core(&self) -> Result<CellFill, String> {
        Ok(CellFill {
            from: self.from.to_core()?,
            onto: rows(&self.onto)?,
            added: units(self.added, "added")?,
            up: self.up,
            repeat: self.repeat,
            values: values(&self.values)?,
        })
    }
}
