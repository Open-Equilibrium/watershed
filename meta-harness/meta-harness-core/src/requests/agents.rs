use std::path::PathBuf;

use crate::requests::Begins::{self, *};
use crate::{
    AddedRoutine, Agent, AgentChange, Automation, Mention, ModelChoice, NewAgent, NewRoutine,
    Permissions, SetChoice,
};

requests! {
    AgentsCall of Host {
        [Nothing] List => agents -> Vec<Agent>;
        [Checked] Create(new: NewAgent) => agent_create -> Agent;
        [Nothing] Remove(name: String) => agent_remove -> PathBuf;
        [Nothing] Routines(name: String) => agent_routines -> Vec<Automation>;
        [Nothing] AddRoutine { name: String, routine: NewRoutine }
            => agent_routine_add -> AddedRoutine;
        [Nothing] RemoveRoutine { name: String, id: String } => agent_routine_remove -> ();
        [Nothing] Update {
            name: String,
            rename: Option<String>,
            icon: Option<String>,
            model: Option<ModelChoice>,
            permissions: Option<Permissions>,
            set: Option<SetChoice>,
        } => agent_update -> Agent;
        [Nothing] Instructions(name: String) => agent_instructions -> String;
        [Nothing] SetInstructions { name: String, text: String } => agent_set_instructions -> ();
        [Nothing] Changes(name: String) => agent_changes -> Vec<AgentChange>;
        [Nothing] Undo { name: String, change: i64 } => agent_undo -> ();
        [Nothing] Apply { name: String, change: i64 } => agent_apply -> ();
        [Checked] Mention { name: String, root: String, thread: String, text: String }
            => agent_mention -> String;
        [Nothing] Mentions(thread: String) => agent_mentions -> Vec<Mention>;
    }
}
