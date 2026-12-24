use std::collections::BTreeSet;

use crate::chart::ChartValue;
use crate::chart_axis::date_of;
use crate::chart_past::{DrawnAt, OverTime, Part, Reader, Turn};
use crate::chart_sum::Found;
use crate::past::Entry;
use crate::store::Store;
use crate::{
    BlockId, Cell, Error, FieldId, FieldKind, LinkedRow, Permission, RowId, Workspace, database,
};

const TOLD: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowTurn {
    Added,
    Restored,
    Deleted,
    Changed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MovedCell {
    pub field: FieldId,
    pub before: Cell,
    pub after: Cell,
    pub links: Vec<LinkedRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MovedRow {
    pub row: LinkedRow,
    pub turn: RowTurn,
    pub before: Option<f64>,
    pub after: Option<f64>,
    pub changes: Vec<MovedCell>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChartMoves {
    pub rows: Vec<MovedRow>,
    pub more: usize,
    pub drawn_at: Option<DrawnAt>,
    pub named: Vec<BlockId>,
}

struct Moved<'a> {
    row: u32,
    entries: &'a [Entry],
    turn: RowTurn,
    before: Option<f64>,
    after: Option<f64>,
    effect: Effect,
}

type Effect = [f64; 2];

fn effect(mean: f64, before: Option<f64>, after: Option<f64>) -> Effect {
    let stands = |side: Option<f64>, part| side.unwrap_or(mean) * part;
    [1.0, 0.25].map(|part| (stands(after, part) - stands(before, part)).abs())
}

fn unnamed(table: BlockId, row: RowId) -> LinkedRow {
    LinkedRow {
        table,
        id: row,
        name: String::new(),
        shown_id: None,
        page: false,
        moved: None,
    }
}

impl<'a> Reader<'a> {
    fn mean(&self, step: usize) -> Option<f64> {
        let of = &self.setup.value;
        matches!(of, ChartValue::Average(_)).then(|| {
            let mut found = Found::default();
            let mut parts = Vec::new();
            for (_, entries) in self.past.all(self.rows) {
                if let (_, Some(number)) = self.at(entries, step, &mut parts) {
                    found.add(number);
                }
            }
            found.value(of).unwrap_or(0.0)
        })
    }

    fn at(
        &self,
        entries: &'a [Entry],
        step: usize,
        parts: &mut Vec<Part<'a>>,
    ) -> (Turn, Option<f64>) {
        let turn = self.stand(entries, step, parts);
        let there = turn == Turn::There;
        (turn, there.then(|| self.number(parts, step)).flatten())
    }

    fn moved(&self, step: usize, most: usize) -> (Vec<Moved<'a>>, usize) {
        let mean = self.mean(step - 1);
        let (mut found, mut count) = (Vec::new(), 0);
        let mut parts = Vec::new();
        for (row, entries) in self.past.all(self.rows) {
            let (was, before) = self.at(entries, step - 1, &mut parts);
            let (is, after) = self.at(entries, step, &mut parts);
            let effect = effect(mean.unwrap_or(0.0), before, after);
            if before == after || mean.is_none() && effect[0] == 0.0 {
                continue;
            }
            count += 1;
            let place = found.partition_point(|known: &Moved| known.effect >= effect);
            if place == most {
                continue;
            }
            found.truncate(most - 1);
            found.insert(
                place,
                Moved {
                    row,
                    entries,
                    turn: match (was, is) {
                        (Turn::Missing, Turn::There) => RowTurn::Added,
                        (Turn::Deleted, Turn::There) => RowTurn::Restored,
                        (Turn::There, Turn::There) => RowTurn::Changed,
                        _ => RowTurn::Deleted,
                    },
                    before,
                    after,
                    effect,
                },
            );
        }
        (found, count)
    }

    fn told(&self, moved: &Moved<'a>, step: usize) -> Vec<MovedCell> {
        if moved.turn != RowTurn::Changed {
            return Vec::new();
        }
        let (mut before, mut after) = (Vec::new(), Vec::new());
        self.stand(moved.entries, step - 1, &mut before);
        self.stand(moved.entries, step, &mut after);
        let shown = |column, kind, parts: &[Part<'a>], step| {
            let cell = self.cell(column, parts, step);
            match (kind, &cell) {
                (FieldKind::File, Cell::Text(_)) => Cell::Files(Vec::new()),
                (FieldKind::Agent, Cell::Text(stored)) => {
                    serde_json::from_str(stored).map_or(Cell::Empty, Cell::Agent)
                }
                _ => cell,
            }
        };
        let cells = self.fields().enumerate().map(|(at, field)| MovedCell {
            field: field.id.clone(),
            before: shown(at, field.kind, &before, step - 1),
            after: shown(at, field.kind, &after, step),
            links: Vec::new(),
        });
        cells.filter(|cell| cell.before != cell.after).collect()
    }
}

impl OverTime {
    pub fn moves(&self, label: &str) -> ChartMoves {
        self.largest_moves(label, TOLD)
    }

    pub(crate) fn largest_moves(&self, label: &str, most: usize) -> ChartMoves {
        let read = self.reading(|past, pasts| {
            let (steps, known, ends) = self.window(past);
            let starts = steps.starts[known..].iter().take(ends.len());
            let step = 1 + starts.skip(1).position(|start| date_of(*start) == label)?;
            let reader = Reader::new(self, past, pasts, &ends)?;
            let (moved, count) = reader.moved(step, most);
            let rows = moved.iter().filter_map(|moved| {
                Some(MovedRow {
                    row: unnamed(self.table.clone(), RowId::parse(past.key(moved.row))?),
                    turn: moved.turn,
                    before: moved.before,
                    after: moved.after,
                    changes: reader.told(moved, step),
                })
            });
            Some((rows.collect(), count - moved.len()))
        });
        let Some((read, drawn_at)) = read else {
            return ChartMoves::default();
        };
        let (rows, more) = read.unwrap_or_default();
        ChartMoves {
            rows,
            more,
            drawn_at: Some(drawn_at),
            named: Vec::new(),
        }
    }
}

impl<S: Store> Workspace<S> {
    pub fn chart_moves(
        &mut self,
        drawn: &OverTime,
        mut moves: ChartMoves,
    ) -> Result<ChartMoves, Error> {
        let mut named = BTreeSet::new();
        for moved in &mut moves.rows {
            moved.row = self.named_row(&drawn.table, &moved.row.id)?;
            named.extend(moved.row.moved.clone());
            for cell in &mut moved.changes {
                let link = drawn.database.field(&cell.field)?.link.clone();
                let Some(link) = link else { continue };
                named.insert(link.clone());
                for row in [&cell.before, &cell.after].into_iter().flat_map(linked) {
                    if cell.links.iter().all(|known| known.id != *row) {
                        let known = self.named_row(&link, row)?;
                        named.extend(known.moved.clone());
                        cell.links.push(known);
                    }
                }
            }
        }
        moves.named = named.into_iter().collect();
        Ok(moves)
    }

    fn named_row(&mut self, table: &BlockId, row: &RowId) -> Result<LinkedRow, Error> {
        let (there, now) = self.living(table, row)?;
        let unnamed = LinkedRow {
            moved: (now != *row).then(|| there.clone()),
            ..unnamed(table.clone(), row.clone())
        };
        let Some(database) = self.database(&there)? else {
            return Ok(unnamed);
        };
        let name = self.row_title(&there, &now)?;
        let standing = database::numbered_row(self.table_doc(&there)?, &there, &now, &database)?;
        let (shown_id, page) = standing.unwrap_or_default();
        Ok(LinkedRow {
            name,
            shown_id,
            page,
            ..unnamed
        })
    }
}

fn linked(cell: &Cell) -> &[RowId] {
    match cell {
        Cell::Links(rows) => rows,
        _ => &[],
    }
}
