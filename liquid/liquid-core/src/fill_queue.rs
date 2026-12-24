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

fn check_of(table: &BlockId, row: &RowId) -> String {
    format!("{table} {row}")
}

impl<S: Store> Workspace<S> {
    pub fn next_work(&mut self, ready: bool) -> Result<Work, Error> {
        let mut trouble = None;
        let unchecked = match ready {
            true => self.unchecked_rows()?,
            false => Vec::new(),
        };
        for (table, row) in unchecked {
            if self.puts_off(&check_of(&table, &row)) {
                continue;
            }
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
            if self.puts_off(&run.id) {
                continue;
            }
            let asking = self.unless_refused(&run.id, |this| {
                let approved = this.approved(&run.automation)?;
                Ok(match this.stage(&run, approved.as_ref())? {
                    Stage::Changed | Stage::Over | Stage::GoesOn => this.take_up(&run)?,
                    Stage::Asks if ready => this.take_up(&run)?,
                    _ => Asking::Gone,
                })
            });
            match asking {
                Ok(None | Some(Asking::Gone)) => {}
                Ok(Some(Asking::Ran(ran))) => return Ok(Work::Ran(ran)),
                Ok(Some(Asking::Ask(question, ask))) => {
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
        let work = match task {
            Task::Check { table, row, .. } => check_of(table, row),
            Task::Fill { id, .. } => id.clone(),
        };
        let decided = self.unless_refused(&work, |this| match task {
            Task::Check { table, row, .. } => this
                .checked(table, row, ask, answers)
                .map(|applied| applied.map(|applied| Decided::Checked(Box::new(applied)))),
            Task::Fill { id, question } => this
                .answer(id, *question, answers)
                .map(|ran| ran.map(|ran| Decided::Ran(Box::new(ran)))),
        });
        match decided {
            Ok(decided) => Ok(decided.flatten().unwrap_or(Decided::Nothing)),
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
