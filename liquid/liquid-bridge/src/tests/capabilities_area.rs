use super::capabilities::text;
use super::space::{Space, all_of, every_entry};
use crate::api::capabilities::{
    BridgeBlockReport, BridgeBlockState, BridgeCapabilities, BridgeSkill,
};
use crate::api::capabilities_area::BridgeCapabilityKind;
use crate::api::handoff::BridgeConfigKind;
use crate::api::source::{BridgeSourceList, BridgeSourceRepository};
use crate::api::workspace::BridgeResourceKind;

#[test]
fn the_area_lists_liquids_skills_locked_and_exports_what_was_written() {
    let space = Space::new("capabilities-area");
    let tree = space.capabilities().unwrap();
    assert_eq!(space.capabilities().unwrap().area, tree.area);
    let locked: Vec<_> = tree
        .liquid_skills
        .iter()
        .map(|skill| &*skill.name)
        .collect();
    assert_eq!(locked, ["liquid-apps", "liquid-tables", "liquid-workspace"]);
    assert!(tree.skills.is_empty());
    let skill =
        |name: &str| space.capabilities_new_skill(name.into(), "Checks.".into(), false, None);
    assert!(skill("liquid-apps").is_err());

    let page = space.capabilities_new_instruction(None).unwrap();
    let budget = skill("budget-check").unwrap();
    let nameless = space.capabilities_add_skill_file("".into(), "a.md".into(), Some("".into()));
    let missing = "skill is missing or no identity".to_owned();
    assert_eq!(nameless, Err(missing));
    let script = space.capabilities_add_skill_file(budget.clone(), "check.py".into(), None);
    let script = script.unwrap();
    space
        .capabilities_set_code_text(script.clone(), "print(1)\n".into())
        .unwrap();
    space
        .capabilities_set_description(budget.clone(), "Checks budgets.".into())
        .unwrap();
    let server = space.capabilities_new_mcp_server("github".into(), false, None);
    let server = server.unwrap();
    let fixed = || {
        let servers = space.capabilities().unwrap().mcp_servers;
        servers[0].fixed_version.clone()
    };
    assert_eq!(fixed(), None);
    for (text, version) in [
        (
            r#"{"command": "npx", "args": ["demo@1.2.3"], "env": {}}"#,
            Some("1.2.3"),
        ),
        (r#"{"command": "npx", "args": ["demo"], "env": {}}"#, None),
        ("{ broken", None),
    ] {
        space
            .capabilities_set_code_text(server.clone(), text.into())
            .unwrap();
        assert_eq!(fixed().as_deref(), version);
    }
    let rename = |item: &String, name: &str| space.capabilities_rename(item.clone(), name.into());
    rename(&page, "liquid-apps").unwrap();
    rename(&server, "liquid-tables").unwrap();
    assert!(rename(&budget, "liquid-apps").is_err(), "only a Skill");

    let tree = space.capabilities().unwrap();
    let instruction = &tree.instructions[0];
    assert_eq!(instruction.id, page);
    assert_eq!(instruction.kind, BridgeCapabilityKind::Instruction);
    assert!(instruction.edited.is_some());
    let file = &tree.skills[0].files[0];
    assert_eq!(file.kind, BridgeCapabilityKind::SkillCode);
    let exported = space.capabilities_export().unwrap();
    assert_eq!(exported.instructions[0].name, "liquid-apps");
    assert_eq!(exported.skills.len(), 4);
    let written = &exported.skills[0];
    assert_eq!(written.name, "budget-check");
    assert!(written.files.contains(&text("check.py", "print(1)\n")));
    let described = |file: &crate::api::capabilities::BridgeCapabilityText| {
        file.name == "SKILL.md" && file.text.contains("Checks budgets.")
    };
    assert!(written.files.iter().any(described));
    assert_eq!(exported.mcp_servers, [text("liquid-tables", "{ broken")]);
    space.capabilities_delete(server).unwrap();
    assert!(space.capabilities().unwrap().mcp_servers.is_empty());
}

#[test]
fn a_host_version_is_imported_once_and_only_a_differing_one_is_taken_over() {
    let space = Space::new("capabilities-take-over");
    let changes = space.hear(1, all_of(BridgeResourceKind::Capabilities));
    let skill = |name: &str| BridgeSkill {
        name: name.into(),
        files: vec![text(
            "SKILL.md",
            &format!("---\nname: {name}\ndescription: Notes.\n---\n\nBody.\n"),
        )],
    };
    let repository = BridgeSourceRepository {
        owner: "Open-Equilibrium".into(),
        name: "watershed".into(),
    };
    let source = space.add_repositories(space.area.clone(), None, vec![repository]);
    let source = source.unwrap().remove(0);
    let mut tabs = space.source_tabs(source.clone()).unwrap().into_iter();
    let tab = tabs.find(|tab| tab.list == BridgeSourceList::PullRequests);
    let link = format!("liquid://source/{source}/pulls/{}", tab.unwrap().id);
    let server = "{\"command\": \"gh\", \"args\": [], \"env\": {}}";
    let desired = BridgeCapabilities {
        instructions: vec![text("Triage", &format!("Read [Open]({link}).\n"))],
        skills: vec![skill("liquid-apps"), skill("notes")],
        mcp_servers: vec![text("github", server)],
        sets: None,
        sent: None,
    };
    space.capabilities().unwrap();
    let import = || space.capabilities_import("This Mac".into(), desired.clone());
    import().unwrap();
    let newest = || space.entries(every_entry()).remove(0).title;
    let imported = "Took over 1 instruction, 1 skill and 1 MCP server from “This Mac”";
    assert_eq!(newest(), imported);
    assert!(import().is_err());

    let report = |state, host_text: Option<&str>| BridgeBlockReport {
        kind: BridgeConfigKind::McpServer,
        name: "github".into(),
        state,
        error: None,
        host_text: host_text.map(Into::into),
        host_files: None,
        deletes: None,
    };
    let shown = space.capabilities_export().unwrap();
    let take = |report: BridgeBlockReport| {
        space.capabilities_take_over("Build server".into(), shown.clone(), vec![report])
    };
    for state in [BridgeBlockState::Failed, BridgeBlockState::Pending] {
        assert!(take(report(state, None)).is_err());
    }
    let ours = BridgeBlockReport {
        kind: BridgeConfigKind::Skill,
        name: "liquid-apps".into(),
        host_files: Some(skill("liquid-apps").files),
        ..report(BridgeBlockState::Differs, None)
    };
    assert!(take(ours).is_err(), "Liquid's own Skill stays its own");
    assert_eq!(newest(), imported);
    let before = changes.lock().unwrap().len();
    let host = server.replace("{}", "{\"GITHUB_TOKEN\": null}");
    let differs = report(BridgeBlockState::Differs, Some(&host));
    take(differs.clone()).unwrap();
    assert!(changes.lock().unwrap().len() > before);
    let taken = "Took over “github.json” from “Build server”";
    assert_eq!(newest(), taken);
    assert!(take(differs).unwrap_err().contains("since it was shown"));
    assert_eq!(newest(), taken);
    let tree = space.capabilities().unwrap();
    let github = space.capabilities_code_text(tree.mcp_servers[0].id.clone());
    assert!(github.unwrap().contains("GITHUB_TOKEN"));
    assert_eq!(tree.skills.len(), 1);
    assert_eq!(tree.github_links, [tree.instructions[0].id.clone()]);
}

#[test]
fn simultaneous_first_opens_all_read_the_one_capabilities_area() {
    for round in 0..25 {
        let space = Space::new(&format!("capabilities-first-open-{round}"));
        let start = std::sync::Barrier::new(4);
        let open = || {
            start.wait();
            space.capabilities().map(|tree| tree.area)
        };
        let areas: Vec<_> = std::thread::scope(|scope| {
            let opens: Vec<_> = (0..4).map(|_| scope.spawn(open)).collect();
            opens.into_iter().map(|open| open.join().unwrap()).collect()
        });
        let same = areas.iter().all(|area| area.is_ok() && *area == areas[0]);
        assert!(same, "{areas:?}");
    }
}

#[test]
fn a_host_version_is_imported_while_two_of_one_name_keep_all_from_being_sent() {
    let space = Space::new("capabilities-import-in-a-clash");
    space.capabilities().unwrap();
    space.capabilities_new_instruction(None).unwrap();
    let shown = space.capabilities_export().unwrap();
    let new_skill = || space.capabilities_new_skill("review".into(), "Checks.".into(), false, None);
    space.capabilities_delete(new_skill().unwrap()).unwrap();
    let deletion = space.entries(every_entry()).remove(0).actions;
    let twin = new_skill().unwrap();
    space.revert(deletion, None).unwrap();
    assert!(space.capabilities_export().unwrap_err().contains("review"));

    let differs = |kind, name: &str| BridgeBlockReport {
        kind,
        name: name.into(),
        state: BridgeBlockState::Differs,
        error: None,
        host_text: (kind == BridgeConfigKind::Instruction).then(|| "Be brief.\n".into()),
        host_files: (kind == BridgeConfigKind::Skill).then(|| vec![text("SKILL.md", "Look.\n")]),
        deletes: None,
    };
    let import = |found: BridgeBlockReport| {
        space.capabilities_take_over("Build server".into(), shown.clone(), vec![found])
    };
    import(differs(BridgeConfigKind::Instruction, "Untitled")).unwrap();
    let changed = import(differs(BridgeConfigKind::Instruction, "Untitled"));
    assert!(changed.unwrap_err().contains("since it was shown"));
    for (name, why) in [("review", "Two skills"), ("liquid-apps", "Liquid's own")] {
        let refused = import(differs(BridgeConfigKind::Skill, name)).unwrap_err();
        assert!(refused.contains(why) && refused.contains(name), "{refused}");
    }
    space.capabilities_delete(twin).unwrap();
    let sent = space.capabilities_export().unwrap();
    assert_eq!(sent.instructions, [text("Untitled", "Be brief.\n")]);
}
