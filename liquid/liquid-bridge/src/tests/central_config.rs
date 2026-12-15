use crate::api::central_config::{
    approve_with, central_config_with, propose_instruction_with, propose_skill_with,
};
use crate::api::session::{RUNTIME, run};

use super::skills::{Home, start};

const LIQ: &str = "/Users/someone/Library/Application Support/Liquid/bin/liq";

#[test]
fn an_instruction_is_proposed_and_approved_into_the_central_config() {
    let home = Home::new("instruction");
    let (service, host) = start(&home.0);
    let number = propose_instruction_with(&host, "news-bot", "Read the feeds.").unwrap();
    assert_eq!(run(host.host.pending()).unwrap().len(), 1);
    approve_with(&host, number).unwrap();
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
    assert!(propose_skill_with(&host, "liquid-apps", "edited").is_err());
    let number = propose_skill_with(&host, "weekly-review", "Summarize the week.").unwrap();
    approve_with(&host, number).unwrap();
    let config = central_config_with(&host).unwrap();
    let skill = config
        .skills
        .iter()
        .find(|skill| skill.name == "weekly-review")
        .unwrap();
    assert_eq!(skill.text, "Summarize the week.");
    assert!(!skill.liquid);
    let liquid = config
        .skills
        .iter()
        .find(|skill| skill.name == "liquid-apps")
        .unwrap();
    assert!(liquid.liquid);
    RUNTIME.block_on(service.stop());
}
