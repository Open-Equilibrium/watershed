use serde::{Deserialize, Serialize};

use crate::hosts::{Access, ClientKind};
pub(crate) use crate::requests::{
    AgentsCall, ConfigCall, GitCall, HostCall, HostsCall, ProjectCall, RemoteCall, ThreadCall,
};
use crate::{GitActionRequest, Secret};

pub const CLIENT_HEADER: &str = "meta-harness-client";

pub const API_HEADER: &str = "meta-harness-api";

pub const PAIRING_HEADER: &str = "meta-harness-pairing";

pub const API_VERSION: u32 = 57;

pub const UNKNOWN_REQUEST: &str = "Meta-Harness does not understand this request";

pub(crate) const PREVIEW_CHUNK: usize = 16 * 1024;
pub(crate) const PREVIEW_WRITE: usize = 4 * PREVIEW_CHUNK;
pub(crate) const PREVIEW_QUEUE: usize = 16;
pub(crate) const DEVICE_WRITE: usize = 64 * 1024;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct DeviceCall {
    pub connection: String,
    pub thread: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DeviceCallRefusal {
    NotPassed,
    Refused,
    Away,
    Busy,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Pairing {
    pub name: String,
    pub token: Secret,
    pub access: Access,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct T3Pairing {
    pub url: String,
    pub code: Secret,
    pub environment: String,
    pub label: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Call {
    Liquid(Box<Call>),
    Host(HostCall),
    Remote(RemoteCall),
    Invite {
        kind: ClientKind,
        access: Access,
    },
    Hosts(HostsCall),
    Project {
        root: String,
        call: ProjectCall,
    },
    Thread {
        root: String,
        id: String,
        call: ThreadCall,
    },
    Git {
        checkout: Checkout,
        call: GitCall,
    },
    Config(ConfigCall),
    Agents(AgentsCall),
    WriteToDeviceLine {
        connection: String,
        data: String,
    },
}

macro_rules! calls {
    ($($variant:ident: $call:ty),*) => {
        $(impl From<$call> for Call {
            fn from(call: $call) -> Self {
                Self::$variant(call)
            }
        })*
    };
}

calls!(Agents: AgentsCall, Config: ConfigCall, Host: HostCall, Hosts: HostsCall, Remote: RemoteCall);

pub(crate) const MAX_MESSAGE_BYTES: usize = 176 * 1024 * 1024;

pub(crate) fn socket_config() -> tokio_tungstenite::tungstenite::protocol::WebSocketConfig {
    tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default()
        .max_message_size(Some(MAX_MESSAGE_BYTES))
        .max_frame_size(Some(MAX_MESSAGE_BYTES))
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Checkout {
    Project(String),
    Listed {
        root: String,
        remote: String,
    },
    Thread {
        root: String,
        id: String,
    },
    Repository {
        root: String,
        id: String,
        repository: String,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Stream {
    Subscribe {
        root: String,
        id: String,
        reach: crate::Reach,
    },
    Resume {
        root: String,
        id: String,
        since: crate::StreamPoint,
        reach: crate::Reach,
    },
    AgentAnnouncements,
    ThreadChanges,
    HostNotices,
    DeviceCalls,
    TakeDeviceCall(String),
    CallDevice(String),
    Update(UpdateTo),
    ProviderSetup(String),
    ScheduledTasks,
    LiquidTasks(Option<(String, String)>),
    Servers {
        root: String,
        id: String,
    },
    Automations {
        root: String,
        id: String,
    },
    LineageChanges {
        root: String,
        id: String,
    },
    GitWatch(Checkout),
    GitRun {
        checkout: Checkout,
        request: GitActionRequest,
    },
    Terminal {
        root: String,
        id: String,
        terminal: String,
        cols: u16,
        rows: u16,
    },
    CommandOutput {
        root: String,
        id: String,
        item: crate::event::ItemId,
    },
    LinkedThread {
        root: String,
        id: String,
        environment: String,
        thread: String,
        through: Option<String>,
    },
    Preview {
        root: String,
        id: String,
        connection: String,
        port: u16,
    },
    BrowserTabs {
        root: String,
        id: String,
    },
    BrowserView {
        root: String,
        id: String,
        connection: String,
        tab: String,
        width: u16,
        height: u16,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UpdateTo {
    Newest,
    Version(String),
    BackFrom(String),
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UpdateStep {
    Says(String),
    Refused(String),
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(untagged)]
pub(crate) enum Request {
    Call { id: u64, call: Box<Call> },
    Stream { id: u64, stream: Stream },
    Cancel { cancel: u64, behind: bool },
    Credit { credit: u64 },
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(untagged)]
pub(crate) enum Reply {
    Ok { id: u64, ok: serde_json::Value },
    Error { id: u64, error: String },
    Item { id: u64, item: serde_json::Value },
    End { id: u64, end: () },
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub t3_version: String,
    pub pid: u32,
    pub revision: u64,
    pub reconciled: bool,
    pub liq: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct RemoteStatus {
    pub port: u16,
    pub addresses: Vec<String>,
    pub waiting: Option<String>,
}
