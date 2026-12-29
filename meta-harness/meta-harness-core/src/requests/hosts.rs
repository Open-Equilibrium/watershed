use crate::api::{RemoteStatus, T3Pairing};
use crate::hosts::{Access, HostList};
use crate::requests::Begins::{self, *};
use crate::{AgentCarry, CarriedTools, Secret};

requests! {
    HostsCall of Host {
        [Nothing] T3Pairing { label: String } => t3_pairing -> T3Pairing;
        [Nothing] Carry { thread: String, carry: Box<AgentCarry> } => adopt_agent -> ();
        [Nothing] CarryTools { thread: String, tools: CarriedTools } => carry_tools -> ();
        [Nothing] Adopted { thread: String, handoff: String } => agent_adopted -> bool;
        [Nothing] FreeDeviceCalls(thread: String) => free_device_calls -> ();
        [Nothing] HoldsLimits => holds_limits -> bool;
        [Nothing] Revoke(name: String) => revoke_client -> ();
        [Nothing] Add { address: String, code: Secret, access: Option<Access> };
        [Nothing] List => hosts -> HostList;
        [Nothing] Remove(name: String) => host_remove -> String;
    }
}

requests! {
    RemoteCall of Host {
        [Nothing] On { port: u16 } => remote_on -> RemoteStatus;
        [Nothing] Off => remote_off -> ();
        [Nothing] Status => remote_status -> Option<RemoteStatus>;
    }
}
