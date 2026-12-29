use meta_harness_core::{ForceStop, HostNotices, PressureWarning, ProviderLabel, ProviderUpdate};

use crate::api::session::{AgentHost, RUNTIME, run};
use crate::frb_generated::StreamSink;
use crate::mirror::Mirror;
use crate::stream::{attach, reconnect, until_ended};

#[derive(Debug, Clone, PartialEq)]
pub struct BridgePressureAgent {
    pub thread_id: Option<String>,
    pub agent: String,
    pub memory_bytes: i64,
    pub cpu_cores: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeHostPressure {
    pub warnings: Vec<PressureWarning>,
    pub disk_free_bytes: Option<i64>,
    pub mac_memory: bool,
    pub mac_agent_bytes: Option<i64>,
    pub by_cpu: bool,
    pub agents: Vec<BridgePressureAgent>,
}

#[flutter_rust_bridge::frb]
#[derive(Debug, Clone, PartialEq)]
pub struct BridgeHostNotices {
    pub pressure: Option<BridgeHostPressure>,
    pub updates: Vec<ProviderUpdate>,
    #[frb(default = "const []")]
    pub providers: Vec<ProviderLabel>,
}

impl AgentHost {
    pub fn update_provider(&self, instance: String) -> Result<(), String> {
        run(self.host.update_provider(&instance))
    }

    pub fn force_stop(&self, thread: String) -> Result<ForceStop, String> {
        run(self.host.force_stop(&thread))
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
