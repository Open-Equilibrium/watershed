use meta_harness_core::{HostNotices, HostPressure, PressureAgent};

use super::visible::Visible;
use super::{fitting, mirrors};
use crate::api::host_notices::{BridgeHostNotices, BridgeHostPressure, BridgePressureAgent};

mirrors! {
    (agent: PressureAgent) -> BridgePressureAgent {
        thread_id: agent.thread, agent: agent.agent.name(), memory_bytes, cpu_cores,
    }
    (pressure: HostPressure) -> BridgeHostPressure {
        warnings,
        disk_free_bytes: fitting(pressure.disk_free_bytes),
        mac_agent_bytes: fitting(pressure.mac_memory.as_ref().and_then(|mac| mac.agent_bytes)),
        mac_memory: pressure.mac_memory.is_some(),
        by_cpu,
        agents,
    }
    (notices: HostNotices) -> BridgeHostNotices { pressure, updates, providers }
}
