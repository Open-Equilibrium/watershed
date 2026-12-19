use std::path::{Path, PathBuf};

use meta_harness_core::{Change, Service, ServiceConfig};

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
    let service = RUNTIME
        .block_on(Service::start(ServiceConfig {
            home: home.to_path_buf(),
            t3: t3.into(),
            acp_agents: Vec::new(),
        }))
        .expect("the service starts");
    let host = AgentHost::connect(Some(home.to_string_lossy().into_owned())).unwrap();
    (service, host)
}

#[test]
fn liquids_skills_name_the_liq_command_where_it_is_installed() {
    let found = skills(LIQ);
    let names: Vec<&str> = found
        .iter()
        .filter_map(|change| match change {
            Change::Skill { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(names, ["liquid-workspace", "liquid-tables", "liquid-apps"]);
    for change in &found {
        let Change::Skill {
            files: Some(files), ..
        } = change
        else {
            panic!("a skill with files");
        };
        assert!(files["SKILL.md"].contains(LIQ));
        assert!(!files["SKILL.md"].contains("{{LIQ}}"));
    }
}
