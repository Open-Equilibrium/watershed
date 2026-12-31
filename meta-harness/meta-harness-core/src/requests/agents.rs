use std::path::PathBuf;

use crate::requests::Begins::{self, *};
use crate::{
    AddedRoutine, Agent, AgentChange, ArrivedChoice, ArrivedRoutine, Automation, Mention,
    ModelChoice, NewAgent, NewRoutine, Permissions, RoutineStanding, SetChoice,
};

requests! {
    AgentsCall of Host {
        [Nothing] List => agents -> Vec<Agent>;
        [New(new.permissions)] Create(new: NewAgent) => agent_create -> Agent;
        [Nothing] Remove(name: String) => agent_remove -> PathBuf;
        [Nothing] Routines(name: String) => agent_routines -> Vec<Automation>;
        [Checked] AddRoutine { name: String, routine: NewRoutine }
            => agent_routine_add -> AddedRoutine;
        [Nothing] PrepareRoutine(id: String) => agent_routine_prepare -> ();
        [Checked] RequestRoutine { thread: String, routine: NewRoutine }
            => agent_routine_request -> RoutineStanding;
        [Nothing] RoutineStanding(id: String) => agent_routine_standing -> RoutineStanding;
        [Nothing] WithdrawRoutine(id: String) => agent_routine_withdraw -> RoutineStanding;
        [Nothing] LeaveRoutine(id: String) => agent_routine_leave -> RoutineStanding;
        [Nothing] RemoveRoutine { name: String, id: String, created_at: String }
            => agent_routine_remove -> ();
        [Nothing] Update {
            name: String,
            rename: Option<String>,
            icon: Option<String>,
            model: Option<ModelChoice>,
            permissions: Option<Permissions>,
            set: Option<SetChoice>,
        } => agent_update -> Agent;
        [Nothing] Instructions(name: String) => agent_instructions -> String;
        [Nothing] SetInstructions { name: String, before: String, text: String }
            => agent_set_instructions -> ();
        [Nothing] Changes(name: String) => agent_changes -> Vec<AgentChange>;
        [Checked] Undo { name: String, change: i64 } => agent_undo -> ();
        [Checked] Apply { name: String, change: i64 } => agent_apply -> ();
        [Nothing] ArrivedRoutines { name: String, outside: bool }
            => agent_arrived_routines -> Vec<ArrivedRoutine>;
        [Checked] StartRoutines { name: String, routines: Vec<ArrivedChoice> }
            => agent_start_routines -> ();
        [Nothing] GoOnWithout { name: String, job: String } => agent_go_on_without -> ();
        [Nothing] ConfirmRoutines { name: String, routines: Vec<ArrivedChoice>, outside: bool }
            => agent_confirm_routines -> ();
        [Checked] Mention { name: String, root: String, thread: String, text: String }
            => agent_mention -> String;
        [Nothing] Mentions(thread: String) => agent_mentions -> Vec<Mention>;
    }
}
