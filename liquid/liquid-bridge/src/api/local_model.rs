use std::sync::Arc;

use liquid_core::{
    Answer, Ask, AskState, Asking, BlockId, Changed, Error, LocalModel, ModelFailure, ModelState,
    RowId, Trial,
};

use super::automation::{BridgeFill, BridgeRan};
use super::database::BridgeFieldCell;
use super::replica::LiquidWorkspace;
use super::workspace::BridgeResourceKind;
use crate::given::given;
use crate::message::message;
use crate::mirror::Mirror;
use crate::state::{Inner, locked};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeModelStage {
    TooLittleMemory,
    NoGraphics,
    Missing,
    Loading,
    Paused,
    Interrupted,
    NoSpace,
    WrongFile,
    Checking,
    Ready,
    Removing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLocalModel {
    pub name: String,
    pub maker: String,
    pub license: String,
    pub license_url: String,
    pub source: String,
    pub bytes: i64,
    pub memory: i64,
    pub update: Option<i64>,
    pub millis_per_row: Option<i64>,
    pub stage: BridgeModelStage,
    pub loaded: i64,
    pub total: i64,
    pub seconds_left: Option<i64>,
    pub needs: i64,
    pub has: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeModelTurnKind {
    Idle,
    Done,
    Canceled,
    Stopped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeModelTurn {
    pub kind: BridgeModelTurnKind,
    pub ran: Vec<BridgeRan>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeWaiting {
    pub id: String,
    pub automation: String,
    pub name: String,
    pub table: String,
    pub row: String,
    pub title: String,
    pub confirmed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeOpenRow {
    pub automation: String,
    pub table: String,
    pub row: String,
    pub needs: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BridgeTrialCount {
    pub filled: i64,
    pub wrong: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTried {
    pub kind: BridgeModelTurnKind,
    pub counts: Vec<BridgeTrialCount>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeHeldRow {
    pub row: String,
    pub at: i64,
    pub checked: bool,
    pub cells: Vec<BridgeFieldCell>,
}

pub(crate) fn built_in_model() -> Option<Arc<dyn LocalModel>> {
    None
}

enum Work {
    Idle,
    Ran(Box<BridgeRan>),
    Check(BlockId, RowId, Ask),
    Fill(String, Ask),
}

impl BridgeModelTurn {
    fn of(kind: BridgeModelTurnKind) -> Self {
        Self {
            kind,
            ran: Vec::new(),
            reason: None,
        }
    }

    fn done(ran: Vec<BridgeRan>) -> Self {
        Self {
            ran,
            ..Self::of(BridgeModelTurnKind::Done)
        }
    }

    fn failed(failure: ModelFailure) -> Self {
        let (kind, reason) = failed(failure);
        Self {
            reason,
            ..Self::of(kind)
        }
    }
}

fn failed(failure: ModelFailure) -> (BridgeModelTurnKind, Option<String>) {
    match failure {
        ModelFailure::Canceled => (BridgeModelTurnKind::Canceled, None),
        ModelFailure::Missing => (BridgeModelTurnKind::Idle, None),
        ModelFailure::Stopped(reason) => (BridgeModelTurnKind::Stopped, Some(reason)),
    }
}

impl LiquidWorkspace {
    pub(crate) fn attach_model(&mut self, model: Arc<dyn LocalModel>, computer: &str) {
        locked(&self.inner).workspace.set_computer(computer);
        let shared = Arc::downgrade(&self.inner);
        model.watch(Box::new(move || {
            if let Some(shared) = shared.upgrade() {
                locked(&shared).notify_all_of(BridgeResourceKind::LocalModel);
            }
        }));
        self.model = Some(model);
    }

    fn ready_model(&self) -> Option<&Arc<dyn LocalModel>> {
        self.model
            .as_ref()
            .filter(|model| model.state() == ModelState::Ready)
    }

    pub fn local_model(&self) -> Option<BridgeLocalModel> {
        let model = self.model.as_ref()?;
        Some((model.info(), model.state()).mirror())
    }

    pub fn load_model(&self) {
        if let Some(model) = &self.model {
            model.load();
        }
    }

    pub fn pause_model(&self) {
        if let Some(model) = &self.model {
            model.pause();
        }
    }

    pub fn remove_model(&self) {
        if let Some(model) = &self.model {
            model.remove();
        }
    }

    pub fn cancel_model(&self) {
        if let Some(model) = &self.model {
            model.cancel();
        }
    }

    pub fn asks(&self) -> Result<Vec<BridgeWaiting>, String> {
        self.ask(|workspace| workspace.asks()).map(Mirror::mirror)
    }

    pub fn open_rows(&self) -> Result<Vec<BridgeOpenRow>, String> {
        self.ask(|workspace| workspace.open_rows())
            .map(Mirror::mirror)
    }

    pub fn confirm_asks(
        &self,
        confirmed: Vec<String>,
        declined: Vec<String>,
    ) -> Result<(), String> {
        let mut inner = self.writable().map_err(message)?;
        let changed = inner.workspace.confirm_asks(&confirmed, &declined);
        let mut changed = changed.map_err(message)?;
        changed.push(Changed::Asks);
        inner.notify(&changed);
        Ok(())
    }

    pub fn rows_to_fill(&self, automation: String) -> Result<i64, String> {
        let automation = given(&automation, "automation")?;
        self.ask(|workspace| workspace.rows_to_fill(&automation))
            .map(Mirror::mirror)
    }

    pub fn fill_empty_rows(&self, automation: String) -> Result<i64, String> {
        let automation = given(&automation, "automation")?;
        let mut inner = self.writable().map_err(message)?;
        let owner = inner.owner();
        let filled = inner.workspace.fill_empty_rows(&owner, &automation);
        let (rows, changed) = filled.map_err(message)?;
        inner.notify(&changed);
        Ok(rows.mirror())
    }

    pub fn held_rows(&self, table: String) -> Result<Vec<BridgeHeldRow>, String> {
        let table = given(&table, "table")?;
        let mut inner = self.state()?;
        let owner = inner.owner();
        let held = inner.workspace.held_rows(&owner, &table);
        held.map(Mirror::mirror).map_err(message)
    }

    pub fn work_on_next(&self) -> Result<BridgeModelTurn, String> {
        let model = self.ready_model();
        match self.next_work(model.is_some())? {
            Work::Idle => Ok(BridgeModelTurn::of(BridgeModelTurnKind::Idle)),
            Work::Ran(ran) => Ok(BridgeModelTurn::done(vec![*ran])),
            Work::Check(table, row, ask) => self.decided(&ask, |inner, answers| {
                let checked = inner.workspace.checked(&table, &row, &ask, answers);
                let Some(applied) = checked? else {
                    return Ok(Vec::new());
                };
                inner
                    .settle(Ok(applied))
                    .map(|applied| applied.ran.mirror())
            }),
            Work::Fill(id, ask) => self.decided(&ask, |inner, answers| {
                match inner.workspace.answer(&id, answers)? {
                    Asking::Ran(ran) => inner.settle(Ok(*ran)).map(|ran| vec![ran.mirror()]),
                    Asking::Ask(_) | Asking::Gone => Ok(Vec::new()),
                }
            }),
        }
    }

    fn next_work(&self, ready: bool) -> Result<Work, String> {
        let mut inner = self.writable().map_err(message)?;
        if ready {
            let unchecked = inner.workspace.unchecked_rows().map_err(message)?;
            for (table, row) in unchecked {
                let ask = inner.workspace.check_ask(&table, &row).map_err(message)?;
                if let Some(ask) = ask {
                    return Ok(Work::Check(table, row, ask));
                }
            }
        }
        for waiting in inner.workspace.asks().map_err(message)? {
            let due = match waiting.state {
                AskState::Over => true,
                AskState::Ready => ready,
                AskState::Unconfirmed => false,
            };
            if !due {
                continue;
            }
            match inner.workspace.ask(&waiting.id).map_err(message)? {
                Asking::Ask(ask) => return Ok(Work::Fill(waiting.id, ask)),
                Asking::Ran(ran) => {
                    let ran = inner.settle(Ok(*ran)).map_err(message)?;
                    return Ok(Work::Ran(Box::new(ran.mirror())));
                }
                Asking::Gone => {}
            }
        }
        Ok(Work::Idle)
    }

    fn decided(
        &self,
        ask: &Ask,
        write: impl FnOnce(&mut Inner, &[Answer]) -> Result<Vec<BridgeRan>, Error>,
    ) -> Result<BridgeModelTurn, String> {
        let Some(model) = self.ready_model() else {
            return Ok(BridgeModelTurn::of(BridgeModelTurnKind::Idle));
        };
        let answers = match model.decide(ask) {
            Ok(answers) => answers,
            Err(failure) => return Ok(BridgeModelTurn::failed(failure)),
        };
        let mut inner = self.writable().map_err(message)?;
        Ok(match write(&mut inner, &answers) {
            Ok(ran) => BridgeModelTurn::done(ran),
            Err(error) => BridgeModelTurn::failed(ModelFailure::Stopped(message(error))),
        })
    }

    pub fn trial_rows(&self, table: String, fill: BridgeFill) -> Result<Vec<String>, String> {
        let (table, fill) = (given(&table, "table")?, fill.to_core()?);
        self.ask(|workspace| workspace.trial_rows(&table, &fill))
            .map(Mirror::mirror)
    }

    pub fn try_row(
        &self,
        table: String,
        row: String,
        fill: BridgeFill,
    ) -> Result<BridgeTried, String> {
        let nothing = |kind, reason| BridgeTried {
            kind,
            counts: Vec::new(),
            reason,
        };
        let (table, row) = (given(&table, "table")?, given(&row, "row")?);
        let fill = fill.to_core()?;
        let asked = self.ask(|workspace| workspace.trial_ask(&table, &row, &fill))?;
        let (Some((ask, own)), Some(model)) = (asked, self.ready_model()) else {
            return Ok(nothing(BridgeModelTurnKind::Idle, None));
        };
        let mut trial = Trial::default();
        let tried = model.decide(&ask).and_then(|answers| {
            let added = trial.add(&own, &answers);
            added.map_err(|error| ModelFailure::Stopped(message(error)))
        });
        Ok(match tried {
            Ok(()) => BridgeTried {
                kind: BridgeModelTurnKind::Done,
                counts: Vec::from(trial.counts).mirror(),
                reason: None,
            },
            Err(failure) => {
                let (kind, reason) = failed(failure);
                nothing(kind, reason)
            }
        })
    }
}
