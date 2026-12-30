use std::collections::{HashMap, HashSet};

use automerge::{AutoCommit, ObjId, ReadDoc};

use crate::database::{self, CELLS, FIELDS, Index, OPTIONS, ROWS};
use crate::{BlockId, Cell, Error, FieldId, FieldKind, RowId, model};

struct Column {
    kind: FieldKind,
    several: bool,
    turned: bool,
    options: HashSet<String>,
}

pub(crate) struct CellWriter {
    rows: ObjId,
    columns: HashMap<String, Column>,
}

pub(crate) struct RowCells<'a> {
    row: &'a RowId,
    pub(crate) entry: ObjId,
    cells: ObjId,
    keyed: HashSet<String>,
    several: HashSet<String>,
}

impl CellWriter {
    pub(crate) fn new(
        doc: &AutoCommit,
        table: &BlockId,
        turned: HashSet<&FieldId>,
    ) -> Result<Self, Error> {
        let entry = database::entry(doc, table)?;
        let fields = database::map(doc, &entry, FIELDS)?;
        let mut columns = HashMap::new();
        for field in model::sorted_in(doc, &fields) {
            let id = FieldId::stored(&field.id);
            let (entry, kind) = database::field(doc, table, &id)?;
            let options = match kind {
                FieldKind::Select => model::sorted_in(doc, &database::map(doc, &entry, OPTIONS)?),
                _ => Vec::new(),
            };
            let column = Column {
                kind,
                several: database::holds(doc, table, &id)?.1,
                turned: turned.contains(&id),
                options: options.into_iter().map(|option| option.id).collect(),
            };
            columns.insert(field.id, column);
        }
        Ok(Self {
            rows: database::map(doc, &entry, ROWS)?,
            columns,
        })
    }

    pub(crate) fn row<'a>(
        &self,
        doc: &AutoCommit,
        index: &Index,
        row: &'a RowId,
    ) -> Result<RowCells<'a>, Error> {
        index.cells(row).ok_or(Error::NotFound)?;
        let entry = model::live_in(doc, &self.rows, row.as_str()).ok_or(Error::NotFound)?;
        let cells = database::map(doc, &entry, CELLS)?;
        let (mut keyed, mut several) = (HashSet::new(), HashSet::new());
        for held in doc.map_range(&cells, ..) {
            if let Some((field, _)) = held.key.split_once('/') {
                keyed.insert(field.to_owned());
            }
            if held.conflict {
                several.insert(held.key.to_string());
            }
        }
        Ok(RowCells {
            row,
            entry,
            cells,
            keyed,
            several,
        })
    }

    pub(crate) fn set(
        &self,
        doc: &mut AutoCommit,
        index: &mut Index,
        row: &RowCells,
        field: &FieldId,
        (value, by_person): (&Cell, bool),
    ) -> Result<bool, Error> {
        let key = field.as_str();
        let column = self.columns.get(key).ok_or(Error::NotFound)?;
        let stored = match (column.kind, value) {
            (FieldKind::Link | FieldKind::File, _) => return Ok(false),
            (FieldKind::Select, Cell::Select(_) | Cell::Options(_)) if column.several => {
                return Ok(false);
            }
            (kind, _) if kind == FieldKind::Id || kind.from_history() => {
                return Err(Error::WrongKind);
            }
            (_, Cell::Empty)
            | (FieldKind::Text, Cell::Text(_))
            | (FieldKind::Checkbox, Cell::Checkbox(_)) => value.clone(),
            (FieldKind::Number | FieldKind::Date | FieldKind::Checkbox, Cell::Text(_))
                if column.turned =>
            {
                value.clone()
            }
            (FieldKind::Number, Cell::Number(number)) if number.is_finite() => {
                Cell::Number(number + 0.0)
            }
            (FieldKind::Date, Cell::Date(day)) if database::valid_date(day) => value.clone(),
            (FieldKind::Select, Cell::Select(option)) => {
                if !column.options.contains(option.as_str()) {
                    return Err(Error::NotFound);
                }
                value.clone()
            }
            _ => return Err(Error::WrongKind),
        };
        let place = (&row.entry, &row.cells, row.row, field);
        let written = (
            by_person,
            column.kind == FieldKind::Select || row.keyed.contains(key),
            row.several.contains(key),
        );
        database::write_one(doc, index, place, &stored, written)?;
        Ok(true)
    }
}
