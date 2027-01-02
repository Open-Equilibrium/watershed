use meta_harness_core::{
    AgentChangeKind, AgentChangeOutcome, ArrivedChoice, Delivery, ElsewhereStanding, NewAgent,
    NewRoutine, Permissions, from_visible, in_time,
};

use crate::api::details::{BridgeAutomation, BridgeSchedule};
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
    pub standing: ElsewhereStanding,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAgentChange {
    pub id: i64,
    pub thread: String,
    pub turn: Option<i64>,
    pub kind: AgentChangeKind,
    pub before: Option<String>,
    pub after: Option<String>,
    pub routine: Option<BridgeAutomation>,
    pub undone: bool,
    pub outcome: Option<AgentChangeOutcome>,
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
    pub outcome: Option<String>,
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
            permissions: permissions.mirror(),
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

    forward! { host;
        agent_instructions(name: String) -> String = (&name);
        agent_set_instructions(name: String, before: String, text: String) -> ()
            = (&name, &before, &text);
        agent_changes(name: String) -> Vec<BridgeAgentChange> = (&name) => Mirror::mirror;
        agent_arrived_routines(name: String, outside: bool) -> Vec<BridgeArrivedRoutine>
            = (&name, outside) => Mirror::mirror;
        agent_confirm_routines(name: String, routines: Vec<ArrivedChoice>, outside: bool) -> ()
            = (&name, &routines, outside);
        agent_start_routines(name: String, routines: Vec<ArrivedChoice>) -> () = (&name, &routines);
        agent_go_on_without(name: String, job: String) -> () = (&name, &job);
        agent_apply(name: String, change: i64) -> () = (&name, change);
        agent_undo(name: String, change: i64) -> () = (&name, change);
    }

    pub fn agent_routine_add(
        &self,
        name: String,
        id: String,
        title: String,
        prompt: String,
        schedule: BridgeSchedule,
        delivery: Delivery,
    ) -> Result<BridgeAddedRoutine, String> {
        run(self.host.agent_routine_add(
            &name,
            NewRoutine {
                id: Some(id),
                title,
                prompt,
                schedule: schedule.to_core()?,
                delivery,
            },
        ))
        .map(Mirror::mirror)
    }

    forward! { host;
        agent_mention(name: String, root: String, thread: String, text: String) -> String
            = (&name, &root, &thread, &text);
        agent_mentions(thread: String) -> Vec<BridgeMention> = (&thread) => Mirror::mirror;
    }
}

pub(crate) fn bridge_permissions(permissions: Permissions) -> BridgePermissions {
    permissions.mirror()
}
