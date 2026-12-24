use std::sync::Arc;

use liquid_core::{Changed, Decided, LocalModel, ModelFailure, ModelState, Trial, Work};

use super::automation::{BridgeFill, BridgeRan};
use super::database::BridgeFieldCell;
use super::replica::LiquidWorkspace;
use super::workspace::BridgeResourceKind;
use crate::given::given;
use crate::message::message;
use crate::mirror::Mirror;
use crate::state::locked;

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
    pub failed: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeOpenRow {
    pub automation: String,
    pub table: String,
    pub row: String,
    pub needs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRowsWaiting {
    pub computer: String,
    pub rows: i64,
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

#[flutter_rust_bridge::frb]
#[derive(Debug, Clone, PartialEq)]
pub struct BridgeHeldRow {
    pub row: String,
    pub at: i64,
    pub checked: bool,
    #[frb(default = false)]
    pub harmless: bool,
    #[frb(default = true)]
    pub readable: bool,
    pub cells: Vec<BridgeFieldCell>,
    #[frb(default = "const []")]
    pub left_out: Vec<BridgeMisfit>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeMisfit {
    pub field: String,
    pub name: String,
    pub text: String,
}

pub(crate) fn built_in_model() -> Option<Arc<dyn LocalModel>> {
    None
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

    pub fn close_model(&self) {
        if let Some(model) = &self.model {
            self.pieces.close(|| model.cancel());
        }
    }

    pub fn asks(&self) -> Result<Vec<BridgeWaiting>, String> {
        self.ask(|workspace| workspace.asks()).map(Mirror::mirror)
    }

    pub fn open_rows(&self) -> Result<Vec<BridgeOpenRow>, String> {
        self.ask(|workspace| workspace.open_rows())
            .map(Mirror::mirror)
    }

    pub fn rows_waiting(&self, table: String) -> Result<Vec<BridgeRowsWaiting>, String> {
        let table = given(&table, "table")?;
        self.ask(|workspace| workspace.rows_waiting(&table))
            .map(Mirror::mirror)
    }

    pub fn confirm_asks(
        &self,
        confirmed: Vec<String>,
        declined: Vec<String>,
    ) -> Result<(), String> {
        let mut inner = self.writable().map_err(message)?;
        let changed = inner.workspace.confirm_asks(&confirmed, &declined);
        let mut changed = inner.said(changed).map_err(message)?;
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
        let (rows, changed) = inner.said(filled).map_err(message)?;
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
        let Some(_piece) = self.pieces.begin() else {
            return Ok(BridgeModelTurn::of(BridgeModelTurnKind::Idle));
        };
        let model = self.ready_model();
        let work = {
            let mut inner = self.writable().map_err(message)?;
            let work = inner.workspace.next_work(model.is_some());
            match inner.said(work).map_err(message)? {
                Work::Idle => return Ok(BridgeModelTurn::of(BridgeModelTurnKind::Idle)),
                Work::Ran(ran) => {
                    let ran = inner.settle(Ok(*ran)).map_err(message)?;
                    return Ok(BridgeModelTurn::done(vec![ran.mirror()]));
                }
                Work::Decide(task, ask) => (task, ask),
            }
        };
        let (task, ask) = work;
        let Some(model) = model else {
            return Ok(BridgeModelTurn::of(BridgeModelTurnKind::Idle));
        };
        let given = model.decide(&ask);
        let mut inner = self.writable().map_err(message)?;
        let decided = match given {
            Ok(answers) => inner.workspace.decided(&task, &ask, &answers),
            Err(ModelFailure::Stopped(reason)) => inner.workspace.undecided(&task, &reason),
            Err(failure) => return Ok(BridgeModelTurn::failed(failure)),
        };
        Ok(match inner.said(decided).map_err(message)? {
            Decided::Nothing => BridgeModelTurn::done(Vec::new()),
            Decided::Ran(ran) => {
                let ran = inner.settle(Ok(*ran)).map_err(message)?;
                BridgeModelTurn::done(vec![ran.mirror()])
            }
            Decided::Checked(applied) => {
                let applied = inner.settle(Ok(*applied)).map_err(message)?;
                BridgeModelTurn::done(applied.ran.mirror())
            }
            Decided::Failed(reason) => {
                inner.notify(&[Changed::Asks]);
                BridgeModelTurn::failed(ModelFailure::Stopped(reason))
            }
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
        let Some(_piece) = self.pieces.begin() else {
            return Ok(nothing(BridgeModelTurnKind::Canceled, None));
        };
        let (table, row) = (given(&table, "table")?, given(&row, "row")?);
        let fill = fill.to_core()?;
        let asked = self.ask(|workspace| workspace.trial_ask(&table, &row, &fill))?;
        let (Some((ask, own)), Some(model)) = (asked, self.ready_model()) else {
            return Ok(nothing(BridgeModelTurnKind::Idle, None));
        };
        let mut trial = Trial::default();
        let tried = model.decide(&ask).and_then(|answers| {
            let added = trial.add(&ask, &own, &answers);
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
