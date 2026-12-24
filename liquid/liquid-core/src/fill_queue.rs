use crate::local_model::{Answer, Ask};
use crate::start::interrupted;
use crate::store::Store;
use crate::waiting_run::Stage;
use crate::{Applied, Asking, BlockId, Error, Ran, RowId, Workspace};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Task {
    Check {
        table: BlockId,
        row: RowId,
        asked: String,
    },
    Fill {
        id: String,
        question: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Work {
    Idle,
    Ran(Box<Ran>),
    Decide(Task, Ask),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decided {
    Nothing,
    Ran(Box<Ran>),
    Checked(Box<Applied>),
    Failed(String),
}

impl<S: Store> Workspace<S> {
    pub fn next_work(&mut self, ready: bool) -> Result<Work, Error> {
        let mut trouble = None;
        let unchecked = match ready {
            true => self.unchecked_rows()?,
            false => Vec::new(),
        };
        for (table, row) in unchecked {
            match self.check_ask(&table, &row) {
                Ok(Some(ask)) => {
                    let asked = ask.print()?;
                    return Ok(Work::Decide(Task::Check { table, row, asked }, ask));
                }
                Ok(None) => {}
                Err(error) => trouble = Some(error),
            }
        }
        let mut runs = self.waiting_runs("")?;
        runs.sort_by_key(|run| (run.failures, run.at));
        for run in runs {
            let asking = self.approved(&run.automation).and_then(|approved| {
                Ok(match self.stage(&run, approved.as_ref())? {
                    Stage::Changed | Stage::Over | Stage::GoesOn => self.take_up(&run)?,
                    Stage::Asks if ready => self.take_up(&run)?,
                    _ => Asking::Gone,
                })
            });
            match asking {
                Ok(Asking::Gone) => {}
                Ok(Asking::Ran(ran)) => return Ok(Work::Ran(ran)),
                Ok(Asking::Ask(question, ask)) => {
                    let task = Task::Fill {
                        id: run.id,
                        question,
                    };
                    return Ok(Work::Decide(task, ask));
                }
                Err(error) => trouble = Some(error),
            }
        }
        trouble.map_or(Ok(Work::Idle), Err)
    }

    pub fn decided(
        &mut self,
        task: &Task,
        ask: &Ask,
        answers: &[Answer],
    ) -> Result<Decided, Error> {
        let decided = match task {
            Task::Check { table, row, .. } => self
                .checked(table, row, ask, answers)
                .map(|applied| applied.map(|applied| Decided::Checked(Box::new(applied)))),
            Task::Fill { id, question } => self
                .answer(id, *question, answers)
                .map(|ran| ran.map(|ran| Decided::Ran(Box::new(ran)))),
        };
        match decided {
            Ok(decided) => Ok(decided.unwrap_or(Decided::Nothing)),
            Err(error) if interrupted(&error) => Err(error),
            Err(error) => {
                let reason = match error {
                    Error::Refused(reason) => reason,
                    _ => "Liquid could not use the model’s answer".into(),
                };
                self.undecided(task, &reason)
            }
        }
    }

    pub fn undecided(&mut self, task: &Task, reason: &str) -> Result<Decided, Error> {
        match task {
            Task::Check { table, row, asked } => {
                let now = self.check_ask(table, row)?;
                let now = now.map(|ask| ask.print()).transpose()?;
                if now.as_ref() != Some(asked) {
                    return Ok(Decided::Nothing);
                }
                if let Some(applied) = self.check_failed(table, row)? {
                    return Ok(Decided::Checked(Box::new(applied)));
                }
            }
            Task::Fill { id, question } => {
                if !self.unanswered(id, *question, reason)? {
                    return Ok(Decided::Nothing);
                }
            }
        }
        Ok(Decided::Failed(reason.to_owned()))
    }
}
