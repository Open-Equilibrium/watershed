use crate::api::{RemoteStatus, T3Pairing};
use crate::hosts::{Access, HostList};
use crate::requests::Begins::{self, *};
use crate::{AgentCarry, CarriedTools, Secret};

requests! {
    HostsCall of Host {
        [Nothing] T3Pairing { label: String } => t3_pairing -> T3Pairing;
        [Nothing] Carry { thread: String, job: String, carry: Box<AgentCarry> } => submit_agent -> crate::AutomationTransferStatus;
        [Nothing] CarryTools { thread: String, tools: CarriedTools } => carry_tools -> ();
        [Nothing] Adopted { thread: String, handoff: String, job: String }
            => agent_adopted -> bool;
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

impl crate::remote::Host {
    pub async fn transfer_agent(
        &self,
        thread: &str,
        job: &str,
        carry: &AgentCarry,
    ) -> Result<(), String> {
        use crate::AutomationTransferStatus as Status;
        match self.submit_agent(thread, job, carry).await? {
            Status::Succeeded => Ok(()),
            Status::Pending => Err(crate::arrival::transfer::PENDING.into()),
            Status::Failed => Err("The transfer failed.".into()),
            Status::Unconfirmed => Err(crate::arrival::UNCONFIRMED.into()),
        }
    }

    pub async fn adopt_agent(&self, thread: &str, carry: &AgentCarry) -> Result<(), String> {
        self.transfer_agent(thread, &crate::t3::fresh_id("transfer"), carry)
            .await
    }
}
