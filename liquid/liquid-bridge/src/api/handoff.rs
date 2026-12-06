use meta_harness_core::remote::Host;
use meta_harness_core::{
    Change, Difference, Direction, Handoff, HandoffOption, ProjectChoice, diff_blocks,
};

use super::session::{AgentHost, AgentSession, run};

/// The state of a thread's move, as T3 reports it (ThreadHandoffBanner states).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeHandoffState {
    Pending,
    Departing,
    Departed,
    Failed,
}

/// A thread's move. The fields that belong to a state are set for that state only.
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

/// A machine a thread can move to. `reason` says why it cannot, or what to choose there.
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
        self.differences.iter().map(config_change).collect()
    }
}

impl AgentSession {
    pub fn handoff_options(&self) -> Result<Vec<BridgeHandoffOption>, String> {
        Ok(run(self.thread.handoff_options())?
            .into_iter()
            .map(handoff_option)
            .collect())
    }

    /// Starts the move. T3 owns it from here; the dialog follows the thread's handoff state.
    pub fn handoff_start(
        &self,
        environment_id: String,
        project_id: Option<String>,
    ) -> Result<BridgeHandoff, String> {
        Ok(handoff_of(run(self
            .thread
            .handoff_start(&environment_id, project_id.as_deref()))?))
    }

    pub fn handoff_cancel(&self) -> Result<(), String> {
        run(self.thread.handoff_cancel())
    }

    pub fn handoff_adopt(&self) -> Result<(), String> {
        run(self.thread.handoff_adopt())
    }
}

impl AgentHost {
    pub fn host_projects(&self) -> Result<Vec<BridgeHostProject>, String> {
        Ok(run(self.host.projects())?
            .into_iter()
            .map(host_project)
            .collect())
    }

    pub fn add_host_project(&self, root: String) -> Result<BridgeHostProject, String> {
        Ok(host_project(run(self.host.add_project(&root))?))
    }

    pub fn clone_host_project(
        &self,
        remote_url: String,
        path: String,
    ) -> Result<BridgeHostProject, String> {
        Ok(host_project(run(self
            .host
            .clone_project(&remote_url, &path))?))
    }

    pub fn configuration_changes(&self, from: &AgentHost) -> Result<BridgeConfigChanges, String> {
        Ok(BridgeConfigChanges {
            differences: run(differences(&from.host, &self.host))?,
        })
    }

    /// Brings the changes the person was shown; the Liquid-only step of the move dialog (ADR-0308).
    pub fn bring_configuration(
        &self,
        from: &AgentHost,
        shown: &BridgeConfigChanges,
    ) -> Result<(), String> {
        let differences = run(differences(&from.host, &self.host))?;
        unchanged(&shown.differences, &differences)?;
        if differences.is_empty() {
            return Ok(());
        }
        let changes: Vec<Change> = differences
            .into_iter()
            .map(|difference| difference.change)
            .collect();
        let number = run(self.host.propose(
            "Configuration brought along with a session move (ADR-0308)",
            changes,
        ))?;
        run(self.host.approve(number)).map(drop)
    }
}

async fn differences(from: &Host, to: &Host) -> Result<Vec<Difference>, String> {
    let from = from.config().await?.blocks;
    let to = to.config().await?.blocks;
    Ok(diff_blocks(&from, &to))
}

pub(crate) fn unchanged(shown: &[Difference], now: &[Difference]) -> Result<(), String> {
    if shown == now {
        Ok(())
    } else {
        Err("The configuration changed after its changes were shown, so nothing was brought. Check the changes again.".to_owned())
    }
}

pub(crate) fn config_change(difference: &Difference) -> BridgeConfigChange {
    let (kind, name) = match &difference.change {
        Change::Instruction { name, .. } => (BridgeConfigKind::Instruction, name),
        Change::Skill { name, .. } => (BridgeConfigKind::Skill, name),
        Change::McpServer { name, .. } => (BridgeConfigKind::McpServer, name),
    };
    BridgeConfigChange {
        kind,
        name: name.clone(),
        direction: match difference.direction {
            Direction::Add => BridgeDirection::Add,
            Direction::Replace => BridgeDirection::Replace,
            Direction::Remove => BridgeDirection::Remove,
        },
    }
}

fn host_project(project: meta_harness_core::HostProject) -> BridgeHostProject {
    BridgeHostProject {
        root: project.root,
        title: project.title,
        remote_url: project.remote_url,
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

fn handoff_option(option: HandoffOption) -> BridgeHandoffOption {
    BridgeHandoffOption {
        environment_id: option.environment_id,
        label: option.label,
        project_id: option.project_id,
        reason: option.reason,
        project_selection_required: option.project_selection_required,
        project_choices: option
            .project_choices
            .into_iter()
            .map(
                |ProjectChoice {
                     id,
                     title,
                     workspace_root,
                 }| BridgeProjectChoice {
                    id,
                    title,
                    workspace_root,
                },
            )
            .collect(),
    }
}
