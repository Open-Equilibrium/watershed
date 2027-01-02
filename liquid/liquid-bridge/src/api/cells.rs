use flutter_rust_bridge::frb;
use liquid_core::{AddressKind, Applied, Error, FieldKind, Origin, Workspace};

use super::database::{BridgeCell, BridgeFieldCell, BridgeNumberFormat};
use super::joined::BridgeConversion;
use super::replica::LiquidWorkspace;
use super::workspace::{BridgeApplied, BridgeDependent, BridgeQuery};
use crate::answers::Asked;
use crate::beside::if_large;
use crate::given::{given, units};
use crate::message::message;
use crate::mirror::{Mirror, told};
use crate::replica_store::Replica;
use crate::state::stamped;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRangeTable {
    pub table: String,
    pub fields: Vec<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRangeRow {
    pub table: i64,
    pub row: String,
}

#[frb]
#[derive(Debug, Clone, PartialEq)]
pub struct BridgeCellRange {
    #[frb(default = 0)]
    pub version: i64,
    #[frb(default = "const []")]
    pub queries: Vec<BridgeQuery>,
    pub tables: Vec<BridgeRangeTable>,
    pub rows: Vec<BridgeRangeRow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRowId {
    pub table: Option<String>,
    pub row: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRegion {
    pub decimal: String,
    pub group: String,
    pub day_first: bool,
    pub currency: String,
    pub language: String,
    pub months: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeClipboard {
    pub text: Option<String>,
    pub html: Option<String>,
    pub own: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeRangeSummary {
    pub cells: i64,
    pub sum: Option<f64>,
    pub average: Option<f64>,
    pub format: Option<BridgeNumberFormat>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgePasteTarget {
    pub range: BridgeCellRange,
    pub height: i64,
    pub width: i64,
    pub grows: bool,
    pub fill: Vec<BridgeFieldCell>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgePasteAnswerKind {
    Empty,
    AsText,
    AddRows,
    Row,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePasteAnswer {
    pub kind: BridgePasteAnswerKind,
    pub row: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAnswers {
    pub asked: String,
    pub answers: Vec<BridgePasteAnswer>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgePasteMisfit {
    NoNumber,
    OtherCurrency,
    NoDate,
    NoCheck,
    TooManyOptions,
    TooManyValues,
    FromOutside,
    NoTable,
    NoFile,
    Missing,
    Several,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeNamedRow {
    pub row: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePasteQuestion {
    pub field: String,
    pub problem: BridgePasteMisfit,
    pub table: Option<String>,
    pub may_add: bool,
    pub rows: Vec<BridgeNamedRow>,
    pub count: i64,
    pub examples: Vec<String>,
    pub as_text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePasteAsked {
    pub asked: String,
    pub questions: Vec<BridgePasteQuestion>,
    pub rows: i64,
    pub columns: i64,
    pub fitting: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLinkedCount {
    pub table: String,
    pub rows: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePasteReport {
    pub applied: Option<BridgeApplied>,
    pub rows: i64,
    pub columns: i64,
    pub changed: i64,
    pub added: i64,
    pub fields: Vec<String>,
    pub options: Vec<String>,
    pub linked: Vec<BridgeLinkedCount>,
    pub names_skipped: bool,
    pub columns_left: i64,
    pub rows_left: i64,
}

#[frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePastedCells {
    pub asked: Option<BridgePasteAsked>,
    pub report: Option<BridgePasteReport>,
    #[frb(default = false)]
    pub continues: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeCellFill {
    pub from: BridgeCellRange,
    pub onto: Vec<BridgeRangeRow>,
    pub added: i64,
    pub up: bool,
    pub repeat: bool,
    pub values: Vec<BridgeFieldCell>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeFilledCell {
    pub text: String,
    pub cell: BridgeCell,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeMadeTable {
    pub applied: BridgeApplied,
    pub rows: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeNewField {
    pub field: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeTypedCell {
    pub version: i64,
    pub table: String,
    pub row: String,
    pub field: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTyped {
    pub applied: Option<BridgeApplied>,
    pub turned: Option<FieldKind>,
    pub address: Option<AddressKind>,
    pub first: bool,
}

#[frb(opaque)]
pub struct BridgeTableCells(liquid_core::TableCells);

#[frb(sync)]
pub fn typed_date(
    region: BridgeRegion,
    text: String,
    held: Option<String>,
    moved: Option<String>,
) -> Option<String> {
    let region: liquid_core::Region = region.mirror();
    region.typed_date(&text, held.as_deref(), moved.as_deref())
}

pub fn cells_for_table(clipboard: BridgeClipboard) -> Option<BridgeTableCells> {
    liquid_core::cells_for_table(&clipboard.mirror()).map(BridgeTableCells)
}

pub fn paste_height(
    clipboard: BridgeClipboard,
    plain: bool,
    fields: Vec<String>,
    height: i64,
    width: i64,
) -> Result<i64, String> {
    let (height, width) = (units(height, "height")?, units(width, "width")?);
    clipboard
        .mirror()
        .paste_height(plain, &fields, height, width)
        .map(Mirror::mirror)
        .map_err(message)
}

fn ids_of(
    workspace: &mut Workspace<Replica>,
    queries: &[BridgeQuery],
) -> Result<Vec<BridgeRowId>, String> {
    let mut ids = Vec::new();
    for query in queries {
        ids.extend(Asked::every(query)?.row_ids(workspace)?);
    }
    Ok(ids)
}

#[frb(sync)]
pub fn changed_rows() -> String {
    "the rows changed meanwhile. Select the cells again.".into()
}

impl BridgeCellRange {
    fn check(
        &self,
        workspace: &mut Workspace<Replica>,
        fill: Option<&BridgeCellFill>,
    ) -> Result<(), Error> {
        if self.queries.is_empty() {
            return Ok(());
        }
        let ids = ids_of(workspace, &self.queries).map_err(Error::Refused)?;
        let before = fill
            .filter(|it| it.up)
            .into_iter()
            .flat_map(|it| it.onto.iter().rev());
        let after = fill.filter(|it| !it.up).into_iter().flat_map(|it| &it.onto);
        let rows = before.chain(&self.rows).chain(after);
        let matches = rows.map(|row| {
            (
                self.tables.get(row.table as usize).map(|t| &t.table),
                &row.row,
            )
        });
        let first = self.tables.first().map(|t| &t.table);
        let current = ids.iter().map(|id| (id.table.as_ref().or(first), &id.row));
        if !matches.eq(current) {
            return Err(Error::Refused(changed_rows()));
        }
        Ok(())
    }
}

impl LiquidWorkspace {
    pub fn row_ids(&self, queries: Vec<BridgeQuery>) -> Result<Vec<BridgeRowId>, String> {
        let mut inner = self.state()?;
        let rows = ids_of(&mut inner.workspace, &queries);
        inner.release_unfollowed();
        rows
    }

    pub fn range_summary(&self, range: BridgeCellRange) -> Result<BridgeRangeSummary, String> {
        let range = range.to_core()?;
        self.ask(|workspace| workspace.range_summary(&range))
            .map(Mirror::mirror)
    }

    pub fn copy_cells(
        &self,
        range: BridgeCellRange,
        names: Option<Vec<String>>,
        region: BridgeRegion,
    ) -> Result<BridgeClipboard, String> {
        let (picked, region) = (range.to_core()?, region.mirror());
        self.ask(|workspace| {
            range.check(workspace, None)?;
            workspace.copy_cells(&picked, names.as_deref(), &region)
        })
        .map(Mirror::mirror)
    }

    pub fn clear_cells(&self, range: BridgeCellRange) -> Result<Option<BridgeApplied>, String> {
        let picked = range.to_core()?;
        self.change_with(|workspace, owner| {
            range.check(workspace, None)?;
            workspace.protect_range(range.version);
            cleared(workspace.clear_cells(owner.clone(), Origin::Ui, &picked))
        })
    }

    pub fn cut_cells(
        &self,
        range: BridgeCellRange,
        region: BridgeRegion,
        copied: BridgeClipboard,
    ) -> Result<Option<BridgeApplied>, String> {
        let (picked, region, copied) = (range.to_core()?, region.mirror(), copied.mirror());
        self.change_with(|workspace, owner| {
            range.check(workspace, None)?;
            let (actor, origin) = (owner.clone(), Origin::Ui);
            cleared(workspace.cut_cells(actor, origin, &picked, &region, &copied))
        })
    }

    pub fn rows_dependents(&self, range: BridgeCellRange) -> Result<Vec<BridgeDependent>, String> {
        let range = range.to_core()?;
        self.ask(|workspace| workspace.rows_dependents(&range))
            .map(Mirror::mirror)
    }

    pub fn remove_rows(
        &self,
        range: BridgeCellRange,
        named: Vec<String>,
    ) -> Result<BridgeApplied, String> {
        let picked = range.to_core()?;
        self.large_with(if_large(picked.rows.len()), |workspace, owner| {
            range.check(workspace, None)?;
            let removed = workspace.remove_rows(owner.clone(), Origin::Ui, &picked, &named);
            let removed = match removed {
                Err(Error::NoChange) => None,
                removed => Some(removed?),
            };
            Ok((removed.clone(), told(removed)))
        })
    }

    pub fn paste_cells(
        &self,
        clipboard: BridgeClipboard,
        target: BridgePasteTarget,
        region: BridgeRegion,
        answers: Option<BridgeAnswers>,
        plain: bool,
    ) -> Result<BridgePastedCells, String> {
        let paste = liquid_core::Paste {
            clipboard: clipboard.mirror(),
            target: target.to_core()?,
            region: region.mirror(),
            answers: answers.map(|answers| answers.to_core()).transpose()?,
        };
        let pasted = paste
            .clipboard
            .text
            .as_deref()
            .map_or(0, |text| text.lines().count());
        let size = pasted
            .max(paste.target.height)
            .max(paste.target.range.rows.len());
        self.large_with(if_large(size), |workspace, owner| {
            target.range.check(workspace, None)?;
            workspace.protect_range(target.range.version);
            let pasted = workspace.paste_cells_as(owner.clone(), Origin::Ui, &paste, plain)?;
            Ok((applied(&pasted), pasted.mirror()))
        })
    }

    pub fn fill_cells(
        &self,
        fill: BridgeCellFill,
        region: BridgeRegion,
        answers: Option<BridgeAnswers>,
    ) -> Result<BridgePastedCells, String> {
        let (picked, region) = (fill.to_core()?, region.mirror());
        let answers = answers.map(|answers| answers.to_core()).transpose()?;
        self.large_with(
            if_large(picked.onto.len().saturating_add(picked.added)),
            |workspace, owner| {
                fill.from.check(workspace, Some(&fill))?;
                workspace.protect_range(fill.from.version);
                let (actor, answers) = (owner.clone(), answers.as_ref());
                let filled = workspace.fill_cells(actor, Origin::Ui, &picked, &region, answers)?;
                let written = BridgePastedCells {
                    continues: filled.continues,
                    ..filled.written.clone().mirror()
                };
                Ok((applied(&filled.written), written))
            },
        )
    }

    pub fn fill_shown(
        &self,
        fill: BridgeCellFill,
        region: BridgeRegion,
        start: i64,
        limit: i64,
    ) -> Result<Vec<Vec<Option<BridgeFilledCell>>>, String> {
        let (picked, region) = (fill.to_core()?, region.mirror());
        let (start, limit) = (units(start, "start")?, units(limit, "limit")?);
        let rows = self.ask(|workspace| {
            fill.from.check(workspace, Some(&fill))?;
            workspace.fill_shown(&picked, &region, start, limit)
        })?;
        Ok(rows.mirror())
    }

    pub fn paste_table(
        &self,
        page: String,
        after: Option<String>,
        replace: Option<String>,
        name: String,
        cells: BridgeTableCells,
        region: BridgeRegion,
    ) -> Result<BridgeMadeTable, String> {
        let (page, after) = (given(&page, "page")?, given(&after, "after")?);
        let replace: Option<liquid_core::ViewId> = given(&replace, "replace")?;
        let region = region.mirror();
        self.change_with(|workspace, owner| {
            let (actor, after): (_, Option<liquid_core::ViewId>) = (owner.clone(), after);
            let place = (&page, after.as_ref(), replace.as_ref());
            let made = workspace.paste_table(actor, Origin::Ui, place, &name, cells.0, &region)?;
            Ok((Some(made.applied.clone()), made.mirror()))
        })
    }

    pub fn add_found_field(&self, table: String) -> Result<BridgeNewField, String> {
        let table = given(&table, "table")?;
        self.change_with(|workspace, owner| {
            let made = workspace.add_found_field(owner.clone(), Origin::Ui, &table)?;
            let shown = BridgeNewField {
                field: made.field.mirror(),
                name: made.name,
            };
            Ok((Some(made.applied), shown))
        })
    }

    pub fn choose_found_kind(
        &self,
        table: String,
        field: String,
        kind: FieldKind,
        address: Option<AddressKind>,
        region: BridgeRegion,
        preview: Option<String>,
    ) -> Result<BridgeApplied, String> {
        let (table, field) = (given(&table, "table")?, given(&field, "field")?);
        let region = region.mirror();
        self.change_maybe(|workspace, owner| {
            if let Some(mark) = preview
                && workspace.field_mark(&table, &field, false)? != mark
            {
                return Ok(None);
            }
            let (actor, kind) = (owner.clone(), (kind, address));
            workspace
                .choose_found_kind(actor, Origin::Ui, &table, &field, kind, &region)
                .map(Some)
        })
        .map(told)
    }

    pub fn convert_field(
        &self,
        table: String,
        field: String,
        kind: FieldKind,
        several: bool,
        address: Option<AddressKind>,
        region: BridgeRegion,
    ) -> Result<BridgeApplied, String> {
        let (table, field) = (given(&table, "table")?, given(&field, "field")?);
        let to = ((kind, several), address);
        let region = region.mirror();
        self.change(|workspace, owner| {
            workspace.convert_field(owner.clone(), Origin::Ui, &table, &field, to, &region)
        })
        .map(Mirror::mirror)
        .map_err(message)
    }

    pub fn conversion(
        &self,
        table: String,
        field: String,
        kind: FieldKind,
        several: bool,
        region: BridgeRegion,
    ) -> Result<BridgeConversion, String> {
        let (table, field) = (given(&table, "table")?, given(&field, "field")?);
        let (to, region) = ((kind, several), region.mirror());
        self.ask(|workspace| workspace.conversion(&table, &field, to, &region))
            .map(Mirror::mirror)
    }

    pub fn type_found(
        &self,
        typed: BridgeTypedCell,
        region: BridgeRegion,
    ) -> Result<BridgeTyped, String> {
        let version = typed.version;
        let typed = liquid_core::TypedCell {
            table: given(&typed.table, "table")?,
            row: given(&typed.row, "row")?,
            field: given(&typed.field, "field")?,
            text: typed.text,
        };
        let region = region.mirror();
        let mut inner = self.writable().map_err(message)?;
        inner
            .workspace
            .check_cell_edit(version, &typed.table, &typed.row, &typed.field)
            .map_err(message)?;
        let owner = inner.owner();
        let made = inner
            .workspace
            .type_found(owner, Origin::Ui, &typed, &region)
            .map(|made| (made.applied, (made.turned, made.first)));
        let (applied, (turned, first)) = inner.settle(made).map_err(message)?;
        Ok(BridgeTyped {
            applied: applied.map(|applied| stamped((applied, inner.workspace.edit_revision()))),
            address: turned.as_ref().and_then(|(_, format)| format.address()),
            turned: turned.map(|(kind, _)| kind),
            first,
        })
    }
}

type Cleared = (Option<Applied>, Option<BridgeApplied>);

fn cleared(cleared: Result<Applied, Error>) -> Result<Cleared, Error> {
    match cleared {
        Err(Error::NoChange) => Ok((None, None)),
        cleared => cleared.map(|applied| (Some(applied.clone()), Some(applied.mirror()))),
    }
}

fn applied(pasted: &liquid_core::Pasted) -> Option<liquid_core::Applied> {
    match pasted {
        liquid_core::Pasted::Written(report) => report.applied.clone(),
        liquid_core::Pasted::Asked { .. } => None,
    }
}
