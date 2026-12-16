use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use meta_harness_core::{Action, Change, Service, ServiceConfig};

use crate::api::session::{AgentHost, RUNTIME, run};
use crate::api::skills::{install_with, skills};

const LIQ: &str = "/Users/someone/Library/Application Support/Liquid/bin/liq";
const MOVED: &str = "/Users/someone/Applications/Liquid/bin/liq";
const MOVED_AGAIN: &str = "/Volumes/Work/Liquid/bin/liq";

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
fn missing_skills_are_installed_at_start_and_a_second_install_changes_nothing() {
    let home = Home::new("missing");
    let (service, host) = start(&home.0);
    install_with(&host, LIQ).unwrap();
    let installed = run(host.host.config()).unwrap().blocks;
    assert_eq!(
        installed.skills.keys().collect::<Vec<_>>(),
        ["liquid-apps", "liquid-tables", "liquid-workspace"]
    );
    assert!(installed.skills["liquid-apps"]["SKILL.md"].contains(LIQ));
    assert!(!installed.skills["liquid-apps"]["SKILL.md"].contains("{{LIQ}}"));
    install_with(&host, LIQ).unwrap();
    assert!(run(host.host.pending()).unwrap().is_empty());
    assert_eq!(
        run(host.host.config()).unwrap().blocks.skills,
        installed.skills
    );
    RUNTIME.block_on(service.stop());
}

#[test]
fn an_outdated_install_is_updated_and_an_older_pending_proposal_is_withdrawn() {
    let home = Home::new("outdated");
    let (service, host) = start(&home.0);
    install_with(&host, MOVED).unwrap();
    let stale = vec![Change::Skill {
        name: "liquid-apps".to_owned(),
        files: Some(BTreeMap::from([(
            "SKILL.md".to_owned(),
            "stale".to_owned(),
        )])),
    }];
    run(host.host.propose("Update Liquid's agent skills", stale)).unwrap();
    assert_eq!(run(host.host.pending()).unwrap().len(), 1);
    install_with(&host, MOVED_AGAIN).unwrap();
    assert!(run(host.host.pending()).unwrap().is_empty());
    let installed = run(host.host.config()).unwrap().blocks;
    assert!(installed.skills["liquid-apps"]["SKILL.md"].contains(MOVED_AGAIN));
    RUNTIME.block_on(service.stop());
}

#[test]
fn an_identical_proposal_filed_by_another_installer_is_approved_not_rejected() {
    let home = Home::new("shared");
    let (service, host) = start(&home.0);
    let other = run(host.host.propose("Add Liquid's agent skills", skills(LIQ))).unwrap();
    install_with(&host, LIQ).unwrap();
    assert!(run(host.host.pending()).unwrap().is_empty());
    let log = run(host.host.log()).unwrap();
    assert!(
        log.iter()
            .any(|entry| entry.proposal == other && entry.action == Action::Approved)
    );
    RUNTIME.block_on(service.stop());
}
