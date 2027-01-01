use flutter_rust_bridge::frb;
use liquid_core::{
    AssignedRow, Changed, ChosenPairing, FillLimit, ImportProgress, MissingPart, TakenOut,
};

use super::chart::BridgeMovedCell;
use super::database::{BridgeCell, BridgeField, BridgeFilter, BridgeSaid};
use super::replica::LiquidWorkspace;
use super::session::{BridgeModelChoice, BridgePermissions};
use crate::given::{each_given, given};
use crate::message::message;
use crate::mirror::Mirror;
use crate::threads;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeTriggerKind {
    RowAdded,
    FieldChanged,
    Clicked,
    DateComes,
    TimeComes,
}

const FEW: usize = 17;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeRepeat {
    Daily,
    Weekdays,
    Weekly,
    Monthly,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTrigger {
    pub minute: Option<u16>,
    pub repeat: Option<(BridgeRepeat, u8)>,
    pub kind: BridgeTriggerKind,
    pub table: String,
    pub field: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeStepKind {
    Set,
    Change,
    AddRow,
    CreatePage,
    Notify,
    Assign,
    Fill,
    ChangeRows,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeCellChange {
    Set,
    Add,
    Remove,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeFill {
    pub read: Vec<String>,
    pub fill: Vec<String>,
    pub instruction: String,
    pub like: u8,
    pub unsure: FillLimit,
}

#[frb]
#[derive(Debug, Clone, PartialEq)]
pub struct BridgeStepCell {
    pub field: String,
    pub value: Option<BridgeCell>,
    pub from: Option<String>,
    #[frb(default = false)]
    pub from_row: bool,
    #[frb(default = "BridgeCellChange.set_")]
    pub change: BridgeCellChange,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeNamedAgent {
    pub id: String,
    pub name: String,
}

#[frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeNewThread {
    pub root: String,
    pub project: String,
    pub model: BridgeModelChoice,
    pub permissions: BridgePermissions,
    pub role: Option<String>,
    pub area: Option<String>,
    pub ask_access: bool,
    #[frb(default = false)]
    pub together: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAssign {
    pub host: String,
    pub host_name: String,
    pub agent: Option<BridgeNamedAgent>,
    pub thread: Option<BridgeNewThread>,
    pub task: String,
}

#[frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeWorker {
    pub host: String,
    pub host_name: String,
    pub thread: String,
    pub agent: Option<BridgeNamedAgent>,
    pub assignment: String,
    #[frb(default = false)]
    pub shared: bool,
    #[frb(default = 0)]
    pub rows: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeStartState {
    Asked,
    Ready,
    Sending,
    Canceled,
    Refused,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeStartRow {
    pub automation: String,
    pub name: String,
    pub table: String,
    pub row: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeStartComment {
    pub page: String,
    pub comment: String,
}

#[flutter_rust_bridge::frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeStart {
    pub id: String,
    pub row: Option<BridgeStartRow>,
    pub comment: Option<BridgeStartComment>,
    pub title: String,
    pub to: BridgeAssign,
    pub thread: Option<String>,
    pub over: Option<String>,
    pub held: bool,
    pub state: BridgeStartState,
    pub refused: Option<String>,
    #[frb(default = false)]
    pub outside: bool,
    pub shows: Option<String>,
    #[frb(default = false)]
    pub unread: bool,
    pub together: Option<String>,
    #[frb(default = false)]
    pub gathers: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeOrderRow {
    pub start: String,
    pub title: String,
    pub previous: Option<BridgeWorker>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLeftRow {
    pub start: String,
    pub title: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeOrder {
    pub title: String,
    pub message: String,
    pub previous: Option<BridgeWorker>,
    pub calls: bool,
    pub fresh: bool,
    pub stale: Option<String>,
    pub rows: Vec<BridgeOrderRow>,
    pub left: Vec<BridgeLeftRow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeThreadPlace {
    pub host: String,
    pub thread: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSharedThreads {
    pub tables: Vec<String>,
    pub taken_out: Vec<TakenOut>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTestMessage {
    pub title: String,
    pub message: String,
}

#[frb]
#[derive(Debug, Clone, PartialEq)]
pub struct BridgeStep {
    pub kind: BridgeStepKind,
    pub field: Option<String>,
    pub value: Option<BridgeCell>,
    pub remove: Option<BridgeCell>,
    pub table: Option<String>,
    pub cells: Vec<BridgeStepCell>,
    pub message: Option<String>,
    pub template: Option<String>,
    pub area: Option<String>,
    pub parent: Option<String>,
    #[frb(default = false)]
    pub row: bool,
    pub assign: Option<BridgeAssign>,
    #[frb(default = "const []")]
    pub only_if: Vec<BridgeFilter>,
    pub fill: Option<BridgeFill>,
    #[frb(default = "const []")]
    pub filters: Vec<BridgeFilter>,
}

#[flutter_rust_bridge::frb]
#[derive(Debug, Clone, PartialEq)]
pub struct BridgeAutomationSetup {
    pub name: String,
    pub trigger: Option<BridgeTrigger>,
    pub conditions: Vec<BridgeFilter>,
    pub steps: Vec<BridgeStep>,
    #[frb(default = false)]
    pub outside: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeAttentionKind {
    TableDeleted,
    FieldRemoved,
    OptionRemoved,
    TemplateDeleted,
    FieldChanged,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAttention {
    pub kind: BridgeAttentionKind,
    pub table: String,
    pub field: Option<String>,
    pub option: Option<String>,
    pub page: Option<String>,
}

#[frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLastRun {
    pub at: i64,
    pub set: i64,
    pub added: i64,
    pub pages: i64,
    pub notified: i64,
    #[frb(default = 0)]
    pub kept: i64,
    #[frb(default = 0)]
    pub assigned: i64,
    #[frb(default = 0)]
    pub skipped: i64,
    #[frb(default = 0)]
    pub filled: i64,
    #[frb(default = 0)]
    pub unsure: i64,
    #[frb(default = 0)]
    pub changed: i64,
    #[frb(default = 0)]
    pub threads: i64,
    pub stopped: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeWorkspaceAutomation {
    pub id: String,
    pub setup: BridgeAutomationSetup,
    pub on: bool,
    pub attention: Option<BridgeAttention>,
    pub last: Option<BridgeLastRun>,
    pub owner: Option<String>,
    pub role: String,
    pub template: Option<String>,
    pub came_with: Option<String>,
    pub missing: Vec<MissingPart>,
    pub pairing: ChosenPairing,
    pub mark: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRan {
    pub automation: String,
    pub name: String,
    pub notices: Vec<String>,
    pub action: Option<String>,
    pub failure: Option<String>,
}

#[frb]
#[derive(Debug, Clone, PartialEq)]
pub struct BridgePlannedStep {
    pub what: String,
    pub skipped: Option<Vec<BridgeSaid>>,
    pub waits: Option<String>,
    #[frb(default = "const []")]
    pub fields: Vec<BridgeField>,
    #[frb(default = "const []")]
    pub rows: Vec<BridgePlannedRow>,
    #[frb(default = 0)]
    pub more: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgePlannedRow {
    pub title: String,
    pub changes: Vec<BridgeMovedCell>,
    pub hidden: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeTestPlan {
    pub title: String,
    pub steps: Vec<BridgePlannedStep>,
    pub failure: Option<String>,
}

impl LiquidWorkspace {
    pub fn run_due(&self) -> Result<(Vec<BridgeRan>, Option<i64>), String> {
        let mut inner = self.writable().map_err(message)?;
        if inner.changing.upgrade().is_some() {
            return Ok((Vec::new(), None));
        }
        let (first, more, next) = inner.workspace.few_due(FEW).map_err(message)?;
        let mut ran = inner.settle(Ok(first)).map_err(message)?;
        if more {
            let rest = Some(ImportProgress::default());
            match self.beside(inner, rest, |workspace, _| workspace.run_due()) {
                Ok(mut rest) => {
                    rest.retain(|run| run.outcome.is_ok() || !ran.contains(run));
                    ran.extend(rest);
                }
                Err(error) if ran.is_empty() => return Err(message(error)),
                Err(error) => {
                    let mut reports: Vec<BridgeRan> = ran.mirror();
                    reports.push(BridgeRan {
                        automation: String::new(),
                        name: String::new(),
                        notices: Vec::new(),
                        action: None,
                        failure: Some(message(error)),
                    });
                    return Ok((reports, next));
                }
            }
        }
        Ok((ran.mirror(), next))
    }

    pub fn automation_denial(
        &self,
        automation: String,
    ) -> Result<Option<(String, String)>, String> {
        let id = given(&automation, "automation")?;
        self.ask(|workspace| match workspace.check_automation_role(&id) {
            Ok(()) => Ok(None),
            Err(liquid_core::Error::Denied { capability, table }) => {
                Ok(Some((capability.to_string(), table)))
            }
            Err(error) => Err(error),
        })
    }

    pub fn test_plan(&self, automation: String) -> Result<BridgeTestPlan, String> {
        let automation = given(&automation, "automation")?;
        self.ask(|workspace| workspace.test_plan(&automation))
            .map(Mirror::mirror)
    }

    pub fn choose_pairing(&self, automation: String) -> Result<(), String> {
        let automation = given(&automation, "automation")?;
        let mut inner = self.writable().map_err(message)?;
        inner.know_this_computer().map_err(message)?;
        let chosen = inner.workspace.choose_pairing(&automation);
        inner.notify(&[Changed::Automations]);
        chosen.map_err(message)
    }

    pub fn starts(&self) -> Result<Vec<BridgeStart>, String> {
        self.ask(|workspace| workspace.starts()).map(Mirror::mirror)
    }

    pub fn confirm_starts(
        &self,
        confirmed: Vec<String>,
        declined: Vec<String>,
    ) -> Result<(), String> {
        self.change_start(|workspace| workspace.confirm_starts(&confirmed, &declined))
    }

    pub fn start_order(
        &self,
        start: String,
        over: Option<String>,
    ) -> Result<Option<BridgeOrder>, String> {
        let mut inner = self.writable().map_err(message)?;
        inner.know_this_computer().map_err(message)?;
        let order = inner.workspace.start_order(&start, over.as_deref());
        if !matches!(&order, Ok(Some(order)) if !order.apart) {
            inner.notify(&[Changed::Starts]);
        }
        order.map(Mirror::mirror).map_err(message)
    }

    pub fn send_starts(
        &self,
        starts: Vec<String>,
        thread: String,
        over: Option<String>,
        message: Option<String>,
    ) -> Result<bool, String> {
        self.change_start(|workspace| {
            workspace.send_order(&starts, &thread, over.as_deref(), message.as_deref())
        })
    }

    pub fn unsend_start(&self, start: String, thread: String) -> Result<bool, String> {
        self.change_start(|workspace| workspace.unsend_start(&start, &thread))
    }

    pub fn refuse_start(&self, start: String, reason: String) -> Result<bool, String> {
        self.change_start(|workspace| workspace.refuse_start(&start, &reason))
    }

    pub fn retry_start(&self, start: String) -> Result<bool, String> {
        self.change_start(|workspace| workspace.retry_start(&start))
    }

    pub fn cancel_start(&self, start: String) -> Result<bool, String> {
        self.change_start(|workspace| workspace.cancel_start(&start))
    }

    pub fn start_outside(&self, start: String) -> Result<bool, String> {
        let owner = self.state()?.owner();
        self.change_start(|workspace| workspace.start_outside(&owner, &start))
    }

    pub fn drop_start(&self, start: String) -> Result<bool, String> {
        self.change_start(|workspace| workspace.drop_start(&start))
    }

    pub fn accept_start(
        &self,
        start: String,
        over: Option<String>,
    ) -> Result<Option<BridgeRan>, String> {
        let mut inner = self.writable().map_err(message)?;
        inner.know_this_computer().map_err(message)?;
        let starts = inner.workspace.starts().map_err(message)?;
        let Some(known) = starts.into_iter().find(|known| known.id == start) else {
            return Ok(None);
        };
        let local = threads::host().is_some_and(|host| host == known.to.host);
        let profile = local.then(|| {
            let folder = self.registry.as_deref();
            let thread = known.thread.as_deref().unwrap_or_default();
            folder
                .and_then(|folder| threads::profile_on(folder, &known.to.host, thread))
                .unwrap_or_else(|| liquid_core::AgentProfileId::new(liquid_core::OTHER_AGENTS))
        });
        let ran = inner
            .workspace
            .accept_start(&start, over.as_deref(), profile.as_ref());
        inner.settle(ran).map(Mirror::mirror).map_err(message)
    }

    pub fn accept_mention(&self, start: String) -> Result<bool, String> {
        let mut inner = self.writable().map_err(message)?;
        let page = inner.workspace.accept_mention(&start).map_err(message)?;
        let Some(page) = page else {
            return Ok(false);
        };
        inner.notify(&[Changed::Starts, Changed::Comments(page, None)]);
        Ok(true)
    }

    pub fn test_without_agent(&self, automation: String) -> Result<BridgeRan, String> {
        let automation = given(&automation, "automation")?;
        let mut inner = self.writable().map_err(message)?;
        let owner = inner.owner();
        let ran = inner.workspace.test_without_agent(&owner, &automation);
        inner.settle(ran).map(Mirror::mirror).map_err(message)
    }

    pub fn test_message(&self, automation: String) -> Result<BridgeTestMessage, String> {
        let automation = given(&automation, "automation")?;
        if !self.read_only {
            self.state()?.know_this_computer().map_err(message)?;
        }
        let (title, message) = self.ask(|workspace| workspace.test_message(&automation))?;
        Ok(BridgeTestMessage { title, message })
    }

    pub fn row_of_thread(
        &self,
        host: String,
        thread: String,
    ) -> Result<Option<AssignedRow>, String> {
        self.ask(|workspace| workspace.row_of_thread(&host, &thread))
            .map(Mirror::mirror)
    }

    pub fn shared_threads(
        &self,
        threads: Vec<BridgeThreadPlace>,
    ) -> Result<BridgeSharedThreads, String> {
        let threads = threads.into_iter();
        let threads: Vec<_> = threads.map(|place| (place.host, place.thread)).collect();
        self.ask(|workspace| workspace.shared_threads(&threads))
            .map(Mirror::mirror)
    }

    pub fn forget_taken_out(
        &self,
        host: String,
        thread: String,
        rows: Vec<String>,
    ) -> Result<(), String> {
        let rows = each_given(&rows, "row")?;
        let mut inner = self.writable().map_err(message)?;
        let forgotten = inner.workspace.forget_taken_out(&host, &thread, &rows);
        forgotten.map_err(message)
    }
}

#[frb(sync)]
pub fn unfinished_automation(setup: &BridgeAutomationSetup, on: bool) -> bool {
    match setup.to_core() {
        Ok(setup) => on && !setup.missing().is_empty(),
        Err(_) => true,
    }
}

#[frb(sync)]
pub fn most_rows_together() -> i64 {
    liquid_core::MAX_ROWS_TOGETHER as i64
}
