use meta_harness_core::HostNotices;

use crate::api::session::{AgentHost, RUNTIME, run};
use crate::frb_generated::StreamSink;
use crate::mirror::Mirror;
use crate::stream::{attach, reconnect, until_ended};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgePressureKind {
    Memory,
    Disk,
    Cpu,
    Io,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePressureWarning {
    pub kind: BridgePressureKind,
    pub since_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgePressureAgent {
    pub thread_id: Option<String>,
    pub agent: String,
    pub memory_bytes: i64,
    pub cpu_cores: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeHostPressure {
    pub warnings: Vec<BridgePressureWarning>,
    pub disk_free_bytes: Option<i64>,
    pub mac_memory: bool,
    pub mac_agent_bytes: Option<i64>,
    pub by_cpu: bool,
    pub agents: Vec<BridgePressureAgent>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeForceStopEnd {
    Stopped,
    ShuttingDown,
    Shared,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BridgeForceStop {
    pub end: BridgeForceStopEnd,
    pub shared_with: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeUpdateState {
    Idle,
    Queued,
    Running,
    Succeeded,
    Failed,
    Unchanged,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeProviderUpdate {
    pub instance: String,
    pub driver: String,
    pub name: String,
    pub version: Option<String>,
    pub latest: Option<String>,
    pub can_update: bool,
    pub state: BridgeUpdateState,
    pub finished_ms: Option<i64>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeProviderLabel {
    pub instance: String,
    pub driver: String,
    pub name: String,
    pub told_apart: bool,
    pub models: Vec<BridgeModelLabel>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeModelLabel {
    pub id: String,
    pub name: String,
}

#[flutter_rust_bridge::frb]
#[derive(Debug, Clone, PartialEq)]
pub struct BridgeHostNotices {
    pub pressure: Option<BridgeHostPressure>,
    pub updates: Vec<BridgeProviderUpdate>,
    #[frb(default = "const []")]
    pub providers: Vec<BridgeProviderLabel>,
}

impl AgentHost {
    pub fn update_provider(&self, instance: String) -> Result<(), String> {
        run(self.host.update_provider(&instance))
    }

    pub fn force_stop(&self, thread: String) -> Result<BridgeForceStop, String> {
        run(self.host.force_stop(&thread)).map(Mirror::mirror)
    }

    pub fn notices(&self, sink: StreamSink<BridgeHostNotices>) -> Result<(), String> {
        attach(sink, |deliver| self.notices_with(deliver))
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub fn notices_with(
        &self,
        mut deliver: impl FnMut(BridgeHostNotices) -> bool + Send + 'static,
    ) -> Result<(), String> {
        let host = self.host.clone();
        let mut ended = self.notices.replace();
        RUNTIME.spawn(async move {
            while let Some(Ok(mut watch)) = reconnect(&mut ended, || host.notices()).await {
                let mut shown = Some(watch.current());
                while let Some(notices) = shown {
                    if !deliver(notices.mirror()) {
                        return;
                    }
                    let Some(next) = until_ended(&mut ended, watch.changed()).await else {
                        return;
                    };
                    shown = next;
                }
                if !deliver(HostNotices::default().mirror()) {
                    return;
                }
            }
        });
        Ok(())
    }

    pub fn notices_stop(&self) {
        self.notices.stop();
    }
}
