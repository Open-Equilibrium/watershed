use std::borrow::Cow;
use std::collections::HashMap;

use crate::Cell;

pub(crate) type Values<'a> = Vec<Option<&'a Cell>>;

#[derive(Clone, Default)]
pub(crate) struct Distinct {
    known: HashMap<Cell, u32>,
    bytes: usize,
    text: bool,
    rows: Vec<u32>,
}

#[cfg(test)]
thread_local! {
    pub(crate) static NUMBERED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Distinct {
    pub(crate) fn blank(rows: usize) -> Self {
        Self {
            rows: vec![0; rows],
            ..Self::default()
        }
    }

    fn number(&mut self, cell: Option<&Cell>) -> u32 {
        #[cfg(test)]
        NUMBERED.set(NUMBERED.get() + 1);
        let Some(cell) = cell else {
            return 0;
        };
        if let Some(&known) = self.known.get(cell) {
            return known;
        }
        let next = self.known.len() as u32 + 1;
        self.bytes += size_of::<(Cell, u32)>() + cell.held_bytes();
        self.text |= matches!(cell, Cell::Text(_));
        self.known.insert(cell.clone(), next);
        next
    }

    pub(crate) fn push(&mut self, cell: Option<&Cell>) {
        let number = self.number(cell);
        self.rows.push(number);
    }

    pub(crate) fn set(&mut self, row: usize, cell: Option<&Cell>) {
        self.rows[row] = self.number(cell);
    }

    pub(crate) fn place<'a>(
        &mut self,
        from: usize,
        rows: impl Iterator<Item = (Option<usize>, Option<&'a Cell>)>,
    ) {
        let mut placed = Vec::new();
        for (was, cell) in rows {
            placed.push(match was {
                Some(was) => self.rows[was],
                None => self.number(cell),
            });
        }
        self.rows.truncate(from);
        self.rows.extend(placed);
    }

    pub(crate) fn arrange(&mut self, order: &[usize]) {
        self.rows = order.iter().map(|&at| self.rows[at]).collect();
    }

    pub(crate) fn at(&self, row: usize) -> usize {
        self.rows[row] as usize
    }

    pub(crate) fn rows(&self) -> impl Iterator<Item = (usize, usize)> {
        self.rows
            .iter()
            .enumerate()
            .map(|(at, &number)| (number as usize, at))
    }

    pub(crate) fn values(&self) -> Values<'_> {
        let mut values = vec![None; self.known.len() + 1];
        for (cell, &number) in &self.known {
            values[number as usize] = Some(cell);
        }
        values
    }

    pub(crate) fn lasts(&self) -> bool {
        !self.text && self.known.len() <= 16 + self.rows.len() / 8
    }

    pub(crate) fn memory(&self) -> usize {
        self.rows.len() * size_of::<u32>() + self.bytes
    }
}

impl<'a> FromIterator<Option<Cow<'a, Cell>>> for Distinct {
    fn from_iter<I: IntoIterator<Item = Option<Cow<'a, Cell>>>>(cells: I) -> Self {
        let mut found = Self::default();
        for cell in cells {
            found.push(cell.as_deref());
        }
        found
    }
}
