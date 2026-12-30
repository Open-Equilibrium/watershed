use meta_harness_core::{Change, Difference, Handoff, diff_blocks};

use super::session::{AgentHost, AgentSession, run};
use super::skills::LiqPaths;
use crate::mirror::Mirror;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeHandoffState {
    Pending,
    Departing,
    Departed,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeHandoff {
    pub state: BridgeHandoffState,
    pub handoff_id: String,
    pub environment_id: String,
    pub label: String,
    pub project_id: Option<String>,
    pub accepted_at: Option<String>,
    pub thread_id: Option<String>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeProjectChoice {
    pub id: String,
    pub title: String,
    pub workspace_root: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeHandoffOption {
    pub environment_id: String,
    pub label: String,
    pub project_id: Option<String>,
    pub reason: Option<String>,
    pub project_selection_required: bool,
    pub project_choices: Vec<BridgeProjectChoice>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeUnfinishedMove {
    pub thread: String,
    pub environment: String,
    pub label: String,
    pub arrived_as: String,
    pub agent: Option<String>,
    pub limited: bool,
    pub reason: String,
    pub trying: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeHostProject {
    pub root: String,
    pub title: String,
    pub remote_url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeConfigKind {
    Instruction,
    Skill,
    McpServer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeDirection {
    Add,
    Replace,
    Remove,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeConfigChange {
    pub kind: BridgeConfigKind,
    pub name: String,
    pub direction: BridgeDirection,
}

#[flutter_rust_bridge::frb(opaque)]
pub struct BridgeConfigChanges {
    differences: Vec<Difference>,
}

impl BridgeConfigChanges {
    pub fn changes(&self) -> Vec<BridgeConfigChange> {
        self.differences.iter().map(Mirror::mirror).collect()
    }
}

impl AgentSession {
    pub fn handoff_options(&self) -> Result<Vec<BridgeHandoffOption>, String> {
        run(self.thread.handoff_options()).map(Mirror::mirror)
    }

    pub fn handoff_start(
        &self,
        environment_id: String,
        project_id: Option<String>,
        request: Option<String>,
    ) -> Result<BridgeHandoff, String> {
        run(self
            .thread
            .handoff_start(&environment_id, project_id.as_deref(), request.as_deref()))
        .map(handoff_of)
    }

    pub fn handoff_decline(&self, request: String) -> Result<(), String> {
        run(self.thread.handoff_decline(&request))
    }

    pub fn link_decline(&self, request: String) -> Result<(), String> {
        run(self.thread.link_decline(&request))
    }

    pub fn handoff_cancel(&self) -> Result<(), String> {
        run(self.thread.handoff_cancel())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeAutomationTransferStatus {
    Pending,
    Succeeded,
    Failed,
    Unconfirmed,
}

impl AgentHost {
    pub fn automation_transfer_handoff(&self, thread: String) -> Result<Option<String>, String> {
        run(self.host.automation_transfer_handoff(&thread))
    }

    pub fn automation_transfer_job(
        &self,
        thread: String,
        handoff: String,
    ) -> Result<Option<String>, String> {
        run(self.host.automation_transfer_job(&thread, &handoff))
    }

    pub fn automation_transfer_status(
        &self,
        thread: String,
        job: String,
    ) -> Result<Option<BridgeAutomationTransferStatus>, String> {
        use meta_harness_core::AutomationTransferStatus as Status;
        Ok(
            run(self.host.automation_transfer_status(&thread, &job))?.map(|status| match status {
                Status::Pending => BridgeAutomationTransferStatus::Pending,
                Status::Succeeded => BridgeAutomationTransferStatus::Succeeded,
                Status::Failed => BridgeAutomationTransferStatus::Failed,
                Status::Unconfirmed => BridgeAutomationTransferStatus::Unconfirmed,
            }),
        )
    }

    pub fn unfinished_moves(&self) -> Result<Vec<BridgeUnfinishedMove>, String> {
        run(self.host.unfinished_moves()).map(Mirror::mirror)
    }

    pub fn finish_move(&self, thread: String) -> Result<(), String> {
        run(self.host.finish_move(&thread))
    }

    pub fn host_projects(&self) -> Result<Vec<BridgeHostProject>, String> {
        run(self.host.projects()).map(Mirror::mirror)
    }

    pub fn git_projects(&self) -> Result<Vec<BridgeHostProject>, String> {
        run(self.host.git_projects()).map(Mirror::mirror)
    }

    pub fn add_host_project(&self, root: String) -> Result<BridgeHostProject, String> {
        run(self.host.add_project(&root)).map(Mirror::mirror)
    }

    pub fn clone_host_project(
        &self,
        remote_url: String,
        path: String,
    ) -> Result<BridgeHostProject, String> {
        run(self.host.clone_project(&remote_url, &path)).map(Mirror::mirror)
    }

    pub fn configuration_changes(&self, from: &AgentHost) -> Result<BridgeConfigChanges, String> {
        Ok(BridgeConfigChanges {
            differences: differences(from, self)?,
        })
    }

    pub fn bring_configuration(
        &self,
        from: &AgentHost,
        shown: &BridgeConfigChanges,
    ) -> Result<(), String> {
        let differences = differences(from, self)?;
        unchanged(&shown.differences, &differences)?;
        if differences.is_empty() {
            return Ok(());
        }
        let liq = LiqPaths::of(self)?;
        let changes: Vec<Change> = differences
            .into_iter()
            .map(|difference| liq.sent_change(difference.change))
            .collect();
        let number = run(self.host.propose(
            "Configuration brought along with a session move (ADR-0308)",
            &changes,
        ))?;
        run(self.host.approve(number)).map(drop)
    }
}

fn differences(from: &AgentHost, to: &AgentHost) -> Result<Vec<Difference>, String> {
    let blocks = |host: &AgentHost| {
        let held = run(host.host.config())?.blocks;
        LiqPaths::of(host).map(|liq| liq.read(held))
    };
    Ok(diff_blocks(&blocks(from)?, &blocks(to)?))
}

pub(crate) fn unchanged(shown: &[Difference], now: &[Difference]) -> Result<(), String> {
    if shown == now {
        Ok(())
    } else {
        Err("The configuration changed after its changes were shown, so nothing was brought. Check the changes again.".to_owned())
    }
}

pub(crate) fn handoff_of(handoff: Handoff) -> BridgeHandoff {
    let base = |state, handoff_id, environment_id, label| BridgeHandoff {
        state,
        handoff_id,
        environment_id,
        label,
        project_id: None,
        accepted_at: None,
        thread_id: None,
        last_error: None,
    };
    match handoff {
        Handoff::Pending {
            handoff_id,
            environment_id,
            label,
            project_id,
            accepted_at,
        } => BridgeHandoff {
            project_id,
            accepted_at,
            ..base(
                BridgeHandoffState::Pending,
                handoff_id,
                environment_id,
                label,
            )
        },
        Handoff::Departing {
            handoff_id,
            environment_id,
            label,
            project_id,
        } => BridgeHandoff {
            project_id,
            ..base(
                BridgeHandoffState::Departing,
                handoff_id,
                environment_id,
                label,
            )
        },
        Handoff::Departed {
            handoff_id,
            environment_id,
            label,
            thread_id,
        } => BridgeHandoff {
            thread_id: Some(thread_id),
            ..base(
                BridgeHandoffState::Departed,
                handoff_id,
                environment_id,
                label,
            )
        },
        Handoff::Failed {
            handoff_id,
            environment_id,
            label,
            last_error,
        } => BridgeHandoff {
            last_error: Some(last_error),
            ..base(
                BridgeHandoffState::Failed,
                handoff_id,
                environment_id,
                label,
            )
        },
    }
}
