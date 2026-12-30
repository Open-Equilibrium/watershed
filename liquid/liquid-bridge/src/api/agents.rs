use meta_harness_core::{ArrivedChoice, NewAgent, NewRoutine, Permissions, from_visible, in_time};

use crate::api::details::{BridgeAutomation, BridgeDelivery, BridgeSchedule};
use crate::api::session::{AgentHost, BridgeModelChoice, BridgePermissions, run};
use crate::api::thread_tools::BridgeSetChoice;
use crate::convert;
use crate::mirror::Mirror;
use crate::threads;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAgent {
    pub id: String,
    pub name: String,
    pub title: String,
    pub icon: String,
    pub named: bool,
    pub root: String,
    pub model: BridgeModelChoice,
    pub permissions: BridgePermissions,
    pub memory: String,
    pub thread: String,
    pub threads: Vec<String>,
    pub next_run_ms: Option<i64>,
    pub set_id: Option<String>,
    pub elsewhere: Option<BridgeElsewhere>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeElsewhere {
    pub host: String,
    pub job: String,
    pub standing: BridgeElsewhereStanding,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeElsewhereStanding {
    Silent,
    Unlinked,
    Unclear,
    Forgotten,
    Arrived,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeAgentChangeKind {
    Name,
    Instructions,
    RoutineAdded,
    RoutineRemoved,
    RoutineChanged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeAgentChangeOutcome {
    Dismissed,
    Discarded,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAgentChange {
    pub id: i64,
    pub thread: String,
    pub turn: Option<i64>,
    pub kind: BridgeAgentChangeKind,
    pub before: Option<String>,
    pub after: Option<String>,
    pub routine: Option<BridgeAutomation>,
    pub undone: bool,
    pub outcome: Option<BridgeAgentChangeOutcome>,
    pub held: bool,
    pub outside_liquid: bool,
    pub shown_in: String,
    pub applies: bool,
    pub created_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeArrivedRoutine {
    pub routine: BridgeAutomation,
    pub prompt: String,
    pub model: Option<BridgeModelChoice>,
    pub permissions: BridgePermissions,
    pub came: bool,
    pub starts: bool,
    pub proposed: bool,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeArrivedChoice {
    pub id: String,
    pub created_at: String,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeMention {
    pub agent: String,
    pub name: String,
    pub title: String,
    pub icon: String,
    pub thread: String,
    pub message: String,
    pub text: String,
    pub created_ms: i64,
    pub answered: bool,
    pub answer: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct BridgeAddedRoutine {
    pub id: String,
    pub webhook: Option<String>,
}

impl std::fmt::Debug for BridgeAddedRoutine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BridgeAddedRoutine")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl AgentHost {
    pub fn agents(&self) -> Result<Vec<BridgeAgent>, String> {
        run(in_time(self.host.agents())).map(Mirror::mirror)
    }

    pub fn agent_start(
        &self,
        root: String,
        model: BridgeModelChoice,
        permissions: BridgePermissions,
        request: String,
        thread: Option<String>,
        choice: BridgeSetChoice,
    ) -> Result<BridgeAgent, String> {
        self.agent_start_in(
            &threads::folder()?,
            root,
            model,
            permissions,
            request,
            thread,
            choice,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn agent_start_in(
        &self,
        folder: &std::path::Path,
        root: String,
        model: BridgeModelChoice,
        permissions: BridgePermissions,
        request: String,
        thread: Option<String>,
        choice: BridgeSetChoice,
    ) -> Result<BridgeAgent, String> {
        let created = run(self.host.agent_create(NewAgent {
            name: None,
            root,
            model: convert::to_model_choice(model)?,
            permissions: permissions.for_creation()?,
            instructions: String::new(),
            request: Some(request),
            thread,
            set: choice.to_core()?,
        }))?;
        if let Err(error) = threads::remember(folder, &created.thread, &created.id) {
            let _ = run(self.host.agent_remove(&created.name));
            return Err(error);
        }
        Ok(created.mirror())
    }

    pub fn agent_remove(&self, name: String) -> Result<String, String> {
        run(self.host.agent_remove(&name)).map(|memory| memory.display().to_string())
    }

    pub fn agent_update(
        &self,
        name: String,
        rename: Option<String>,
        icon: Option<String>,
        model: Option<BridgeModelChoice>,
        permissions: Option<BridgePermissions>,
        choice: Option<BridgeSetChoice>,
    ) -> Result<BridgeAgent, String> {
        if permissions.is_some() {
            return Err("Manage agent permissions in T3 Code.".into());
        }
        let rename = rename.map(|title| from_visible(&title));
        let model = model.map(convert::to_model_choice).transpose()?;
        let set = choice.map(|choice| choice.to_core()).transpose()?;
        run(self.host.agent_update(
            &name,
            rename.as_deref(),
            icon.as_deref(),
            model.as_ref(),
            None,
            set,
        ))
        .map(Mirror::mirror)
    }

    pub fn agent_instructions(&self, name: String) -> Result<String, String> {
        run(self.host.agent_instructions(&name))
    }

    pub fn agent_set_instructions(&self, name: String, text: String) -> Result<(), String> {
        run(self.host.agent_set_instructions(&name, &text))
    }

    pub fn agent_changes(&self, name: String) -> Result<Vec<BridgeAgentChange>, String> {
        run(self.host.agent_changes(&name)).map(Mirror::mirror)
    }

    pub fn agent_arrived_routines(
        &self,
        name: String,
        outside: bool,
    ) -> Result<Vec<BridgeArrivedRoutine>, String> {
        run(self.host.agent_arrived_routines(&name, outside)).map(Mirror::mirror)
    }

    pub fn agent_confirm_routines(
        &self,
        name: String,
        routines: Vec<BridgeArrivedChoice>,
        outside: bool,
    ) -> Result<(), String> {
        let routines: Vec<ArrivedChoice> = routines.mirror();
        run(self.host.agent_confirm_routines(&name, &routines, outside))
    }

    pub fn agent_start_routines(
        &self,
        name: String,
        routines: Vec<BridgeArrivedChoice>,
    ) -> Result<(), String> {
        let routines: Vec<ArrivedChoice> = routines.mirror();
        run(self.host.agent_start_routines(&name, &routines))
    }

    pub fn agent_go_on_without(&self, name: String, job: String) -> Result<(), String> {
        run(self.host.agent_go_on_without(&name, &job))
    }

    pub fn agent_apply(&self, name: String, change: i64) -> Result<(), String> {
        run(self.host.agent_apply(&name, change))
    }

    pub fn agent_undo(&self, name: String, change: i64) -> Result<(), String> {
        run(self.host.agent_undo(&name, change))
    }

    fn check_agent(&self, name: &str) -> Result<(), String> {
        let agent = self
            .agents()?
            .into_iter()
            .find(|a| a.id == name || a.name == name)
            .ok_or("This agent is no longer available.")?;
        agent.permissions.for_creation()?;
        self.project(agent.root)?
            .open(agent.thread)?
            .require_full_access()
    }

    pub fn agent_routine_add(
        &self,
        name: String,
        id: String,
        title: String,
        prompt: String,
        schedule: BridgeSchedule,
        delivery: BridgeDelivery,
    ) -> Result<BridgeAddedRoutine, String> {
        self.check_agent(&name)?;
        run(self.host.agent_routine_add(
            &name,
            NewRoutine {
                id: Some(id),
                title,
                prompt,
                schedule: schedule.to_core()?,
                delivery: delivery.mirror(),
            },
        ))
        .map(Mirror::mirror)
    }

    pub fn agent_mention(
        &self,
        name: String,
        root: String,
        thread: String,
        text: String,
    ) -> Result<String, String> {
        self.check_agent(&name)?;
        self.project(root.clone())?
            .open(thread.clone())?
            .require_full_access()?;
        run(self.host.agent_mention(&name, &root, &thread, &text))
    }

    pub fn agent_mentions(&self, thread: String) -> Result<Vec<BridgeMention>, String> {
        run(self.host.agent_mentions(&thread)).map(Mirror::mirror)
    }
}

pub(crate) fn bridge_permissions(permissions: Permissions) -> BridgePermissions {
    permissions.mirror()
}
