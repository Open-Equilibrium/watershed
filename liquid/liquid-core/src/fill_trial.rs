use crate::fill::{FillLimit, best, choices, own_answers};
use crate::local_model::{Answer, Ask};
use crate::step_condition::known;
use crate::store::Store;
use crate::{BlockId, Choice, Error, FieldId, Fill, RowId, Workspace};

pub const MAX_TRIED: usize = 50;
pub const MIN_TRIED: usize = 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrialCount {
    pub limit: FillLimit,
    pub filled: usize,
    pub wrong: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trial {
    pub rows: usize,
    pub counts: [TrialCount; 3],
}

impl Default for Trial {
    fn default() -> Self {
        let empty = |limit| TrialCount {
            limit,
            filled: 0,
            wrong: 0,
        };
        Self {
            rows: 0,
            counts: FillLimit::ALL.map(empty),
        }
    }
}

impl Trial {
    pub fn add(&mut self, ask: &Ask, own: &[usize], answers: &[Answer]) -> Result<(), Error> {
        ask.check(answers)?;
        if own.len() != answers.len() {
            return Err(Error::OutOfRange);
        }
        let given: Vec<_> = (answers.iter())
            .filter_map(|answer| best(&answer.percents))
            .collect();
        self.rows += 1;
        for count in &mut self.counts {
            let fills = |(_, percent): &(usize, u8)| count.limit.fills(*percent);
            if given.iter().any(fills) {
                count.filled += 1;
            }
            let wrong = |(given, own): (&(usize, u8), &usize)| fills(given) && given.0 != *own;
            if given.iter().zip(own).any(wrong) {
                count.wrong += 1;
            }
        }
        Ok(())
    }
}

impl<S: Store> Workspace<S> {
    pub fn trial_rows(&mut self, table: &BlockId, fill: &Fill) -> Result<Vec<RowId>, Error> {
        let asked = self.sortable(table, fill)?;
        let sorted = self.sorted_by_person(table, &asked, MAX_TRIED, None)?;
        Ok(sorted.into_iter().map(|(row, _)| row).collect())
    }

    pub fn trial_ask(
        &mut self,
        table: &BlockId,
        row: &RowId,
        fill: &Fill,
    ) -> Result<Option<(Ask, Vec<usize>)>, Error> {
        let sortable = self.sortable(table, fill)?;
        let (_, index) = self.database_index(table)?;
        let Some(own) = index.row(row).and_then(|row| own_answers(row, &sortable)) else {
            return Ok(None);
        };
        let asked = self.asked(table, row, fill, &fill.fill)?;
        Ok(Some((asked.ask, own)))
    }

    fn sortable(
        &mut self,
        table: &BlockId,
        fill: &Fill,
    ) -> Result<Vec<(FieldId, Vec<Choice>)>, Error> {
        self.check_fill(table, fill)?;
        let fields = self.fields_of(table)?;
        Ok((fill.fill.iter())
            .filter_map(|id| known(&fields, id))
            .map(|field| {
                let choices = choices(field).into_iter().map(|(choice, _)| choice);
                (field.id.clone(), choices.collect())
            })
            .collect())
    }
}
