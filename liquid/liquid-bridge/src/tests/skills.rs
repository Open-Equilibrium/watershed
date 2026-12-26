use std::collections::BTreeMap;

use meta_harness_core::{Blocks, Change, ClientKind};

use super::hosts::{Memory, Remote};
use super::t3::{Home, start, stop};
use crate::api::capabilities::{BridgeBlockState, BridgeCapabilities, BridgeFollows};
use crate::api::hosts::pair_with;
use crate::api::session::{AgentHost, run};
use crate::api::skills::{LiqPaths, liq_path, skills};

const LIQ: &str = "/Users/someone/Library/Application Support/Liquid/bin/liq";

#[test]
fn liquids_skills_name_the_liq_command_where_it_is_installed() {
    let found = skills(LIQ);
    let names: Vec<&str> = found.iter().map(|skill| skill.name.as_str()).collect();
    assert_eq!(names, ["liquid-apps", "liquid-tables", "liquid-workspace"]);
    for skill in &found {
        let [file] = skill.files.as_slice() else {
            panic!("one file in {}", skill.name);
        };
        assert_eq!(file.name, "SKILL.md");
        assert!(file.text.contains(LIQ));
        assert!(!file.text.contains("{{LIQ}}"));
    }
    let grown: BTreeMap<String, _> = (found.into_iter())
        .map(|skill| (skill.name, skill.files[0].text.repeat(8)))
        .map(|(name, text)| (name, [("SKILL.md".to_owned(), text)].into()))
        .collect();
    let grown = grown.iter().map(|(name, files)| (name.as_str(), files));
    let fits = capability_rules::check_together(grown, &mut capability_rules::Room::for_content());
    assert_eq!(fits, Ok(()), "a host still takes them eight times as long");
}

#[test]
fn only_the_places_of_liquids_own_text_change_with_the_host() {
    let there = "/home/build/.local/bin/liq";
    let paths = LiqPaths::between(LIQ, there);
    let more = format!("\nHere it is \"{LIQ}\", on the build server \"{there}\".\n");
    let blocks = |liq: &str| {
        let ours = skills(liq).into_iter().map(|skill| {
            let text = skill.files[0].text.clone() + &more;
            (skill.name, [("SKILL.md".to_owned(), text)].into())
        });
        Blocks {
            skills: ours.collect(),
            ..Blocks::default()
        }
    };
    assert_eq!(paths.sent(blocks(LIQ)), blocks(there));
    assert_eq!(paths.read(blocks(there)), blocks(LIQ));
}

#[test]
fn liquids_skills_on_a_linked_host_name_the_liq_of_that_host() {
    let home = Home::new("skills-here");
    let (service, here) = start(&home.0);
    let remote = Remote::new("skills-there");
    let tokens = Memory::default();
    let code = remote.code(ClientKind::Device);
    pair_with(&tokens, &remote.url, &code, "liquid-skills").unwrap();
    let there = AgentHost::connect_remote_with(&tokens, &remote.url).unwrap();
    let follows = BridgeFollows {
        workspace: "ws-north".into(),
        name: "Studio North".into(),
    };
    let mut ours = skills(&liq_path().unwrap());
    ours.sort_by(|a, b| a.name.cmp(&b.name));
    let mut review = ours[0].clone();
    let text = &mut review.files[0].text;
    *text = text.replace("name: liquid-apps", "name: review");
    review.name = "review".into();
    ours.push(review);
    let desired = BridgeCapabilities {
        instructions: Vec::new(),
        skills: ours.clone(),
        mcp_servers: Vec::new(),
        sets: None,
        sent: None,
    };
    let folders = [&home, &remote.home];
    for (host, folder) in [&here, &there].into_iter().zip(folders) {
        let to = (follows.clone(), desired.clone());
        host.capabilities_apply_in(&folder.0, to.0, to.1, (Vec::new(), Vec::new()))
            .unwrap();
        assert_eq!(host.capabilities_current().unwrap().skills, ours);
    }
    let held = |host: &AgentHost, name: &str| {
        let blocks = run(host.host.config()).unwrap().blocks;
        blocks.skills[name]["SKILL.md"].clone()
    };
    let liq = remote.home.0.join("liq").to_string_lossy().into_owned();
    let (tables, own) = ("liquid-tables", liq_path().unwrap());
    for (host, liq) in [(&here, &own), (&there, &liq)] {
        for skill in skills(liq) {
            assert_eq!(held(host, &skill.name), skill.files[0].text);
        }
    }
    assert!(held(&there, "review").contains(&own), "a skill of theirs");

    let changes = || there.configuration_changes(&here).unwrap();
    assert!(changes().changes().is_empty());
    let beside = format!("Not {own}uid, nor {own} in a sentence.\n");
    let edited = held(&here, tables) + &beside;
    let notes = format!("\"{own}\" status\n");
    let files = [
        ("SKILL.md".to_owned(), edited.clone()),
        ("notes.md".to_owned(), notes.clone()),
    ]
    .into();
    let change = Change::Skill {
        name: tables.into(),
        files: Some(files),
    };
    let number = run(here.host.propose("Edited", vec![change])).unwrap();
    run(here.host.approve(number)).unwrap();
    there.bring_configuration(&here, &changes()).unwrap();
    let moved = skills(&liq)[1].files[0].text.clone() + &beside;
    assert_eq!(held(&there, tables), moved);
    let blocks = run(there.host.config()).unwrap().blocks;
    assert_eq!(blocks.skills[tables]["notes.md"], notes);

    let compared = there.capabilities_compare("ws-north".into(), desired);
    let compared = compared.unwrap().blocks;
    let differs: Vec<_> = compared
        .into_iter()
        .filter(|block| block.state != BridgeBlockState::Applied)
        .collect();
    let [block] = differs.as_slice() else {
        panic!("only the edited skill differs: {differs:?}");
    };
    let files = block.host_files.as_ref().unwrap().iter();
    let texts: Vec<_> = files.map(|file| file.text.clone()).collect();
    assert_eq!(texts, [edited, notes]);
    stop(service);
    stop(remote.service);
}
