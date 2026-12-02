use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use meta_harness_core::{Change, Service, ServiceConfig};

use crate::api::session::{AgentHost, RUNTIME, run};
use crate::api::skills::{approve_with, offer_with};

const LIQ: &str = "/Users/someone/Library/Application Support/Liquid/bin/liq";
const MOVED: &str = "/Users/someone/Applications/Liquid/bin/liq";
const MOVED_AGAIN: &str = "/Volumes/Work/Liquid/bin/liq";

struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Self {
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

fn start(home: &Path) -> (Service, AgentHost) {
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
fn missing_skills_are_offered_once_while_the_offer_is_pending() {
    let home = Home::new("missing");
    let (service, host) = start(&home.0);
    let offer = offer_with(&host, LIQ).unwrap().expect("offered");
    assert_eq!(offer.summary, "Add Liquid's agent skills");
    let names: Vec<&str> = offer
        .skills
        .iter()
        .map(|skill| skill.name.as_str())
        .collect();
    assert_eq!(names, ["liquid-workspace", "liquid-tables", "liquid-apps"]);
    assert_eq!(offer_with(&host, LIQ).unwrap(), Some(offer.clone()));
    assert_eq!(run(host.host.pending()).unwrap().len(), 1);
    approve_with(&host, LIQ, offer.number).unwrap();
    assert_eq!(offer_with(&host, LIQ).unwrap(), None);
    let installed = run(host.host.config()).unwrap().blocks;
    assert!(installed.skills["liquid-apps"]["SKILL.md"].contains(LIQ));
    assert!(!installed.skills["liquid-apps"]["SKILL.md"].contains("{{LIQ}}"));
    RUNTIME.block_on(service.stop());
}

#[test]
fn an_outdated_install_is_offered_as_an_update_and_a_stale_offer_is_withdrawn() {
    let home = Home::new("outdated");
    let (service, host) = start(&home.0);
    let first = offer_with(&host, LIQ).unwrap().unwrap();
    approve_with(&host, LIQ, first.number).unwrap();
    let moved = offer_with(&host, MOVED).unwrap().expect("offered again");
    assert_eq!(moved.summary, "Update Liquid's agent skills");
    let moved_again = offer_with(&host, MOVED_AGAIN).unwrap().expect("offered");
    assert_ne!(moved_again.number, moved.number);
    assert_eq!(run(host.host.pending()).unwrap().len(), 1);
    assert!(approve_with(&host, MOVED, moved.number).is_err());
    approve_with(&host, MOVED_AGAIN, moved_again.number).unwrap();
    RUNTIME.block_on(service.stop());
}

#[test]
fn approval_installs_only_the_skills_that_were_shown() {
    let home = Home::new("shown");
    let (service, host) = start(&home.0);
    let offer = offer_with(&host, LIQ).unwrap().unwrap();
    assert!(approve_with(&host, MOVED, offer.number).is_err());
    assert!(run(host.host.config()).unwrap().blocks.skills.is_empty());
    RUNTIME.block_on(service.stop());
}

#[test]
fn a_proposal_that_mixes_a_bundled_skill_with_other_changes_stays_pending() {
    let home = Home::new("mixed");
    let (service, host) = start(&home.0);
    let own = BTreeMap::from([("SKILL.md".to_owned(), "mine".to_owned())]);
    run(host.host.propose(
        "Edit my skills",
        vec![
            Change::Skill {
                name: "liquid-apps".into(),
                files: Some(own.clone()),
            },
            Change::Skill {
                name: "my-own".into(),
                files: Some(own),
            },
        ],
    ))
    .unwrap();
    assert!(offer_with(&host, LIQ).unwrap().is_some());
    assert_eq!(run(host.host.pending()).unwrap().len(), 2);
    RUNTIME.block_on(service.stop());
}

#[test]
fn the_offered_content_is_what_approval_installs() {
    let home = Home::new("content");
    let (service, host) = start(&home.0);
    let offer = offer_with(&host, LIQ).unwrap().expect("offered");
    approve_with(&host, LIQ, offer.number).unwrap();
    let installed = run(host.host.config()).unwrap().blocks;
    for skill in &offer.skills {
        assert_eq!(installed.skills[&skill.name]["SKILL.md"], skill.content);
    }
    RUNTIME.block_on(service.stop());
}
