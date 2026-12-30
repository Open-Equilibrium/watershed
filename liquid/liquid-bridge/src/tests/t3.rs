use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use meta_harness_core::{AcpAgent, Service, ServiceConfig};

use crate::api::session::{
    AgentHost, BridgeModelChoice, BridgeNewSession, BridgeOutgoing, BridgePermissions, RUNTIME,
};
use crate::api::thread_tools::{BridgeSetChoice, BridgeToolChanges};

#[path = "../../../../meta-harness/meta-harness-core/tests/common/running.rs"]
#[allow(dead_code)]
mod running;

pub(super) struct Home(pub(super) PathBuf);

impl Home {
    pub(super) fn new(name: &str) -> Self {
        let name = format!("lb-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        Self(dir.canonicalize().expect("canonical"))
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        running::end_all(&self.0);
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(super) fn config(home: &Path, acp_agents: Vec<AcpAgent>) -> ServiceConfig {
    let t3 = std::env::var_os("META_HARNESS_T3").expect("META_HARNESS_T3 names the pinned t3");
    let data = home.join("t3/userdata");
    if !data.exists() {
        let settings = include_str!(
            "../../../../meta-harness/meta-harness-core/tests/fixtures/t3_settings.json"
        );
        std::fs::create_dir_all(&data).expect("T3's data folder");
        std::fs::write(data.join("settings.json"), settings).expect("T3's settings");
    }
    ServiceConfig {
        home: home.to_owned(),
        t3: t3.into(),
        relay: home.join("meta"),
        liq: home.join("liq"),
        acp_agents,
    }
}

pub(super) fn scripted_agent() -> AcpAgent {
    let script = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../meta-harness/meta-harness-core/tests/fixtures/scripted_acp_agent.py");
    AcpAgent {
        id: "scripted".into(),
        command: "/usr/bin/python3".into(),
        args: vec![script.to_string_lossy().into_owned()],
        models: vec!["scripted".into()],
    }
}

pub(super) fn start(home: &Path) -> (Service, AgentHost) {
    let service = RUNTIME.block_on(Service::start(config(home, vec![scripted_agent()])));
    let service = service.expect("the service starts");
    let host = AgentHost::connect(Some(home.to_string_lossy().into_owned()));
    (service, host.expect("Liquid connects"))
}

pub(super) fn stop(service: Service) {
    RUNTIME.block_on(service.stop());
}

pub(super) fn scripted() -> BridgeModelChoice {
    BridgeModelChoice {
        instance: "scripted".into(),
        model: "scripted".into(),
        option_ids: Vec::new(),
        values: Vec::new(),
        toggle_ids: Vec::new(),
    }
}

#[track_caller]
pub(super) fn until(ready: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !ready() {
        assert!(Instant::now() < deadline, "T3 did not apply the change");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[track_caller]
pub(super) fn assert_refused<T>(result: Result<T, impl std::fmt::Display>, text: &str) {
    let error = result.err().expect("the call is refused").to_string();
    assert!(error.contains(text), "{error}");
}

pub(super) fn new_session(thread: impl Into<String>, text: impl Into<String>) -> BridgeNewSession {
    BridgeNewSession {
        thread: thread.into(),
        text: text.into(),
        title: None,
        model: scripted(),
        base: None,
        branch: None,
        worktree: None,
        permissions: BridgePermissions::FullAccess,
        outgoing: BridgeOutgoing::default(),
        choice: BridgeSetChoice::no_set(),
        changes: BridgeToolChanges::default(),
        passes_calls: false,
    }
}
