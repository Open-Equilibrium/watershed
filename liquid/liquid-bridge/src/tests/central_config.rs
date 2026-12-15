use std::collections::BTreeMap;

use meta_harness_core::Change;

use crate::api::central_config::{
    central_config_with, propose_instruction_with, propose_skill_with,
};
use crate::api::session::{RUNTIME, run};

use super::skills::{Home, start};

const LIQ: &str = "/Users/someone/Library/Application Support/Liquid/bin/liq";

#[test]
fn an_instruction_is_filed_and_approved_in_one_call() {
    let home = Home::new("instruction");
    let (service, host) = start(&home.0);
    propose_instruction_with(&host, "news-bot", "Read the feeds.").unwrap();
    assert!(run(host.host.pending()).unwrap().is_empty());
    let config = central_config_with(&host).unwrap();
    let instruction = config
        .instructions
        .iter()
        .find(|item| item.name == "news-bot")
        .unwrap();
    assert_eq!(instruction.text, "Read the feeds.");
    assert!(run(host.host.pending()).unwrap().is_empty());
    RUNTIME.block_on(service.stop());
}

#[test]
fn a_skill_keeps_its_other_files_and_liquids_own_skills_are_read_only() {
    let home = Home::new("skill");
    let (service, host) = start(&home.0);
    crate::api::skills::install_with(&host, LIQ).unwrap();
    let liquid_before = run(host.host.config()).unwrap().blocks.skills["liquid-apps"].clone();
    let seeded = vec![Change::Skill {
        name: "weekly-review".to_owned(),
        files: Some(BTreeMap::from([
            ("SKILL.md".to_owned(), "Summarize the week.".to_owned()),
            ("notes.md".to_owned(), "Keep the notes.".to_owned()),
        ])),
    }];
    let number = run(host.host.propose("Add weekly review", seeded)).unwrap();
    run(host.host.approve(number)).unwrap();
    assert!(propose_skill_with(&host, "liquid-apps", "edited").is_err());
    assert_eq!(
        run(host.host.config()).unwrap().blocks.skills["liquid-apps"],
        liquid_before
    );
    propose_skill_with(&host, "weekly-review", "Summarize the week again.").unwrap();
    let files = run(host.host.config()).unwrap().blocks.skills["weekly-review"].clone();
    assert_eq!(files["SKILL.md"], "Summarize the week again.");
    assert_eq!(files["notes.md"], "Keep the notes.");
    let config = central_config_with(&host).unwrap();
    let skill = config
        .skills
        .iter()
        .find(|skill| skill.name == "weekly-review")
        .unwrap();
    assert_eq!(skill.text, "Summarize the week again.");
    assert!(!skill.liquid);
    let liquid = config
        .skills
        .iter()
        .find(|skill| skill.name == "liquid-apps")
        .unwrap();
    assert!(liquid.liquid);
    RUNTIME.block_on(service.stop());
}
