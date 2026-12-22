use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::provider_labels::{ProviderLabel, provider_labels};
use super::provider_update::{ProviderUpdate, provider_updates};
use super::{Host, each, text};
use crate::t3::{Client, Watch};

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PressureKind {
    Memory,
    Disk,
    Cpu,
    Io,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct PressureWarning {
    pub kind: PressureKind,
    pub since_ms: Option<u64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct PressureAgent {
    pub thread: Option<String>,
    pub agent: String,
    pub memory_bytes: u64,
    pub cpu_cores: Option<f64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct MacMemory {
    pub agent_bytes: Option<u64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct HostPressure {
    pub warnings: Vec<PressureWarning>,
    pub disk_free_bytes: Option<u64>,
    pub mac_memory: Option<MacMemory>,
    pub by_cpu: bool,
    pub agents: Vec<PressureAgent>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct HostNotices {
    pub pressure: Option<HostPressure>,
    #[serde(default)]
    pub updates: Vec<ProviderUpdate>,
    #[serde(default)]
    pub providers: Vec<ProviderLabel>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ForceStopEnd {
    Stopped,
    ShuttingDown,
    Shared,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ForceStop {
    pub end: ForceStopEnd,
    pub shared_with: u32,
}

impl Host {
    pub async fn force_stop(&self, thread: &str) -> Result<ForceStop, String> {
        let result = self
            .client
            .call("orchestration.forceStopThread", json!({"threadId": thread}))
            .await?;
        force_stop_of(&result)
    }

    pub async fn notices(&self) -> Result<Watch<HostNotices>, String> {
        notices(&self.client).await
    }
}

pub(crate) fn force_stop_of(result: &Value) -> Result<ForceStop, String> {
    let end = match result["outcome"].as_str() {
        Some("killed" | "released") => ForceStopEnd::Stopped,
        Some("releasing") => ForceStopEnd::ShuttingDown,
        Some("shared") => ForceStopEnd::Shared,
        _ => return Err("T3 did not say whether the agent stopped.".to_owned()),
    };
    Ok(ForceStop {
        end,
        shared_with: each(&result["sharedWithThreadIds"]).count() as u32,
    })
}

pub(crate) async fn notices(client: &Client) -> Result<Watch<HostNotices>, String> {
    let stream = client
        .stream("subscribeServerConfig", json!({"hostPressure": true}))
        .await?;
    let known = Mutex::new(HostNotices::default());
    Watch::follow(stream, move |event| {
        let mut known = crate::util::lock(&known);
        let next = after(&known, event)?;
        *known = next.clone();
        Some(next)
    })
    .await
}

pub(crate) fn after(known: &HostNotices, event: &Value) -> Option<HostNotices> {
    let next = match event["type"].as_str()? {
        "snapshot" => {
            return Some(HostNotices {
                pressure: pressure_of(&event["config"]["hostPressure"]),
                updates: provider_updates(&event["config"]["providers"]),
                providers: provider_labels(&event["config"]["providers"]),
            });
        }
        "hostPressureUpdated" => HostNotices {
            pressure: pressure_of(&event["payload"]),
            updates: known.updates.clone(),
            providers: known.providers.clone(),
        },
        "providerStatuses" => HostNotices {
            pressure: known.pressure.clone(),
            updates: provider_updates(&event["payload"]["providers"]),
            providers: provider_labels(&event["payload"]["providers"]),
        },
        _ => return None,
    };
    (next != *known).then_some(next)
}

fn rank(level: &Value) -> u8 {
    match level.as_str() {
        Some("severe") => 2,
        Some("elevated") => 1,
        _ => 0,
    }
}

fn pressure_of(sample: &Value) -> Option<HostPressure> {
    let mac = sample.get("macOSMemory");
    let on_mac = mac.filter(|mac| !mac.is_null());
    let warnings: Vec<_> = [
        (PressureKind::Memory, "memory"),
        (PressureKind::Disk, "disk"),
        (PressureKind::Cpu, "cpu"),
        (PressureKind::Io, "io"),
    ]
    .into_iter()
    .filter(|(kind, key)| match (kind, mac) {
        (PressureKind::Memory, Some(Value::Null)) => false,
        (PressureKind::Memory, Some(_)) => rank(&sample[key]) > 0,
        _ => rank(&sample[key]) == 2,
    })
    .map(|(kind, key)| PressureWarning {
        since_ms: match (kind, on_mac) {
            (PressureKind::Memory, Some(mac)) => mac["since"].as_u64(),
            _ => sample["severeSince"][key].as_u64(),
        },
        kind,
    })
    .collect();
    (!warnings.is_empty()).then(|| HostPressure {
        warnings,
        disk_free_bytes: sample["diskFreeBytes"].as_u64(),
        mac_memory: on_mac.map(|mac| MacMemory {
            agent_bytes: mac["agentBytes"].as_u64(),
        }),
        by_cpu: on_mac.is_none() && rank(&sample["cpu"]) > rank(&sample["memory"]),
        agents: each(&sample["heaviestAgents"])
            .map(|agent| PressureAgent {
                thread: agent["threadId"].as_str().map(str::to_owned),
                agent: text(&agent["agent"]),
                memory_bytes: agent["memoryBytes"].as_u64().unwrap_or_default(),
                cpu_cores: agent["cpuCores"].as_f64(),
            })
            .collect(),
    })
}
