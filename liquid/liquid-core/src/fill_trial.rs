use crate::fill::{Unsure, best, choices};
use crate::local_model::{Answer, Ask};
use crate::step_condition::known;
use crate::store::Store;
use crate::{BlockId, Error, Fill, RowId, Workspace};

pub const MAX_TRIED: usize = 50;
pub const MIN_TRIED: usize = 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrialCount {
    pub limit: Unsure,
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
            counts: Unsure::ALL.map(empty),
        }
    }
}

impl Trial {
    pub fn add(&mut self, ask: &Ask, own: &[usize], answers: &[Answer]) -> Result<(), Error> {
        ask.check(answers)?;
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
        let sorted = self.own_answers(table, fill, MAX_TRIED)?;
        Ok(sorted.into_iter().map(|(row, _)| row).collect())
    }

    pub fn trial_ask(
        &mut self,
        table: &BlockId,
        row: &RowId,
        fill: &Fill,
    ) -> Result<Option<(Ask, Vec<usize>)>, Error> {
        let sorted = self.own_answers(table, fill, usize::MAX)?;
        let Some((_, own)) = sorted.into_iter().find(|(known, _)| known == row) else {
            return Ok(None);
        };
        let asked = self.asked(table, row, fill, &fill.fill)?;
        Ok(Some((asked.ask, own)))
    }

    fn own_answers(
        &mut self,
        table: &BlockId,
        fill: &Fill,
        most: usize,
    ) -> Result<Vec<(RowId, Vec<usize>)>, Error> {
        self.check_fill(table, fill)?;
        let fields = self.fields_of(table)?;
        let asked: Vec<_> = (fill.fill.iter())
            .filter_map(|id| known(&fields, id))
            .map(|field| {
                let choices = choices(field).into_iter().map(|(choice, _)| choice);
                (field.id.clone(), choices.collect())
            })
            .collect();
        self.sorted_by_person(table, &asked, most, None)
    }
}
