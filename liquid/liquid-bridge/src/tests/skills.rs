use std::path::{Path, PathBuf};

use meta_harness_core::{AcpAgent, Service, ServiceConfig};

use crate::api::session::{AgentHost, RUNTIME};
use crate::api::skills::skills;

const LIQ: &str = "/Users/someone/Library/Application Support/Liquid/bin/liq";

pub(super) struct Home(pub(super) PathBuf);

impl Home {
    pub(super) fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("liquid-skills-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(super) fn start(home: &Path) -> (Service, AgentHost) {
    let t3 = std::env::var_os("META_HARNESS_T3").expect("META_HARNESS_T3 names the pinned t3");
    let script = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../meta-harness/meta-harness-core/tests/fixtures/scripted_acp_agent.py");
    let service = RUNTIME
        .block_on(Service::start(ServiceConfig {
            home: home.to_path_buf(),
            t3: t3.into(),
            acp_agents: vec![AcpAgent {
                id: "scripted".into(),
                command: "/usr/bin/python3".into(),
                args: vec![script.to_string_lossy().into_owned()],
                models: vec!["scripted".into()],
            }],
        }))
        .expect("the service starts");
    let host = AgentHost::connect(Some(home.to_string_lossy().into_owned())).unwrap();
    (service, host)
}

#[test]
fn liquids_skills_name_the_liq_command_where_it_is_installed() {
    let found = skills(LIQ);
    let names: Vec<&str> = found.iter().map(|skill| skill.name.as_str()).collect();
    assert_eq!(names, ["liquid-workspace", "liquid-tables", "liquid-apps"]);
    for skill in &found {
        let [file] = skill.files.as_slice() else {
            panic!("one file in {}", skill.name);
        };
        assert_eq!(file.name, "SKILL.md");
        assert!(file.text.contains(LIQ));
        assert!(!file.text.contains("{{LIQ}}"));
    }
}
