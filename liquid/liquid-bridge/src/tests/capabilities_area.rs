use std::sync::{Arc, Mutex};

use super::workspace::{open, resource};
use crate::api::capabilities::{
    BridgeBlockReport, BridgeBlockState, BridgeCapabilities, BridgeCapabilityText, BridgeSkill,
};
use crate::api::capabilities_area::BridgeCapabilityKind;
use crate::api::handoff::BridgeConfigKind;
use crate::api::history::BridgeEntryQuery;
use crate::api::workspace::BridgeResourceKind;

const LIQUID_SKILLS: [&str; 3] = ["liquid-apps", "liquid-tables", "liquid-workspace"];

fn text(name: &str, text: &str) -> BridgeCapabilityText {
    BridgeCapabilityText {
        name: name.into(),
        text: text.into(),
    }
}

fn newest_title(workspace: &crate::api::replica::LiquidWorkspace) -> String {
    workspace
        .history(BridgeEntryQuery {
            page: None,
            automation: None,
            origin: None,
            before: None,
            block: None,
            agents: false,
            to_review: false,
            limit: 1,
        })
        .unwrap()
        .entries
        .remove(0)
        .title
}

#[test]
fn the_area_lists_liquids_skills_locked_and_exports_them_without_storing_them() {
    let (_folder, workspace) = open("capabilities-area");
    let tree = workspace.capabilities().unwrap();
    assert_eq!(workspace.capabilities().unwrap().area, tree.area);
    let locked: Vec<&str> = tree
        .liquid_skills
        .iter()
        .map(|skill| skill.name.as_str())
        .collect();
    assert_eq!(locked, LIQUID_SKILLS);
    assert!(tree.skills.is_empty());
    assert!(
        workspace
            .capabilities_new_skill("liquid-apps".into(), "Mine.".into(), None)
            .is_err()
    );

    let page = workspace.capabilities_new_instruction(None).unwrap();
    let script_skill = workspace
        .capabilities_new_skill("budget-check".into(), "Checks budgets.".into(), None)
        .unwrap();
    let script = workspace
        .capabilities_add_skill_file(script_skill.clone(), "check.py".into(), None)
        .unwrap();
    workspace
        .capabilities_set_code_text(script.clone(), "print(1)\n".into())
        .unwrap();

    let tree = workspace.capabilities().unwrap();
    assert_eq!(tree.instructions[0].id, page);
    assert_eq!(tree.instructions[0].kind, BridgeCapabilityKind::Instruction);
    assert!(tree.instructions[0].edited.is_some());
    assert_eq!(
        tree.skills[0].files[0].kind,
        BridgeCapabilityKind::SkillCode
    );
    assert_eq!(tree.skills[0].files[0].name, "check.py");

    let exported = workspace.capabilities_export().unwrap();
    let skills: Vec<&str> = exported
        .skills
        .iter()
        .map(|skill| skill.name.as_str())
        .collect();
    assert_eq!(
        skills,
        [
            "budget-check",
            "liquid-apps",
            "liquid-tables",
            "liquid-workspace"
        ]
    );
    assert_eq!(exported.instructions[0].name, "Untitled");
    assert!(
        exported.skills[0]
            .files
            .contains(&text("check.py", "print(1)\n"))
    );
}

#[test]
fn a_host_version_is_imported_once_and_taken_over_by_item() {
    let (_folder, workspace) = open("capabilities-take-over");
    let changes = Arc::new(Mutex::new(0));
    let counted = changes.clone();
    workspace
        .watch(1, resource(BridgeResourceKind::Capabilities), move |_| {
            *counted.lock().unwrap() += 1;
            true
        })
        .unwrap();
    workspace.capabilities().unwrap();
    let desired = BridgeCapabilities {
        instructions: vec![text("General", "Be brief.\n")],
        skills: vec![
            BridgeSkill {
                name: "liquid-apps".into(),
                files: vec![text(
                    "SKILL.md",
                    "---\nname: liquid-apps\ndescription: x\n---\n",
                )],
            },
            BridgeSkill {
                name: "notes".into(),
                files: vec![text(
                    "SKILL.md",
                    "---\nname: notes\ndescription: Notes.\n---\n\nBody.\n",
                )],
            },
        ],
        mcp_servers: vec![text(
            "github",
            "{\"command\": \"gh\", \"args\": [], \"env\": {}}",
        )],
    };
    workspace
        .capabilities_import("This Mac".into(), desired.clone())
        .unwrap();
    assert_eq!(
        newest_title(&workspace),
        "Took over 1 instruction, 1 skill and 1 MCP server from This Mac"
    );
    assert!(
        workspace
            .capabilities_import("This Mac".into(), desired)
            .is_err()
    );

    let before = *changes.lock().unwrap();
    workspace
        .capabilities_take_over(
            "Build server".into(),
            BridgeBlockReport {
                kind: BridgeConfigKind::McpServer,
                name: "github".into(),
                state: BridgeBlockState::Differs,
                error: None,
                host_text: Some(
                    "{\"command\": \"gh\", \"args\": [], \"env\": {\"GITHUB_TOKEN\": null}}".into(),
                ),
                host_files: None,
            },
        )
        .unwrap();
    assert!(*changes.lock().unwrap() > before);
    assert_eq!(
        newest_title(&workspace),
        "Took over github.json from Build server"
    );
    let tree = workspace.capabilities().unwrap();
    let github = workspace
        .capabilities_code_text(tree.mcp_servers[0].id.clone())
        .unwrap();
    assert!(github.contains("GITHUB_TOKEN"));
    assert_eq!(tree.skills.len(), 1);
}

#[test]
fn only_a_skill_cannot_take_the_name_of_liquids_own_skill() {
    let (_folder, workspace) = open("capabilities-rename");
    workspace.capabilities().unwrap();
    let page = workspace.capabilities_new_instruction(None).unwrap();
    let server = workspace
        .capabilities_new_mcp_server("github".into(), false, None)
        .unwrap();
    let skill = workspace
        .capabilities_new_skill("notes".into(), "Notes.".into(), None)
        .unwrap();
    workspace
        .capabilities_rename(page, "liquid-apps".into())
        .unwrap();
    workspace
        .capabilities_rename(server, "liquid-tables".into())
        .unwrap();
    assert!(
        workspace
            .capabilities_rename(skill, "liquid-apps".into())
            .is_err()
    );
}

#[test]
fn only_a_differing_host_version_is_taken_over() {
    let (_folder, workspace) = open("capabilities-take-over-state");
    workspace.capabilities().unwrap();
    workspace.capabilities_new_instruction(None).unwrap();
    for state in [BridgeBlockState::Failed, BridgeBlockState::Pending] {
        let taken = workspace.capabilities_take_over(
            "Build server".into(),
            BridgeBlockReport {
                kind: BridgeConfigKind::Instruction,
                name: "Untitled".into(),
                state,
                error: Some("unreachable".into()),
                host_text: None,
                host_files: None,
            },
        );
        assert!(taken.is_err());
    }
    assert_eq!(workspace.capabilities().unwrap().instructions.len(), 1);
}

#[test]
fn simultaneous_first_opens_all_read_the_one_capabilities_area() {
    for round in 0..25 {
        let (_folder, workspace) = open(&format!("capabilities-first-open-{round}"));
        let start = std::sync::Barrier::new(4);
        let areas: Vec<Result<String, String>> = std::thread::scope(|scope| {
            let opens: Vec<_> = (0..4)
                .map(|_| {
                    scope.spawn(|| {
                        start.wait();
                        workspace.capabilities().map(|tree| tree.area)
                    })
                })
                .collect();
            opens.into_iter().map(|open| open.join().unwrap()).collect()
        });
        assert!(
            areas.iter().all(|area| area.is_ok() && *area == areas[0]),
            "{areas:?}"
        );
    }
}

#[test]
fn a_view_tab_link_is_sent_as_its_github_address_and_flags_its_instruction() {
    use crate::api::source::{BridgeSourceList, BridgeSourceRepository};

    let (_folder, workspace) = open("capabilities-github-link");
    let (area, ..) = super::workspace::lisbon(&workspace);
    let source = workspace
        .add_repositories(
            area,
            None,
            vec![BridgeSourceRepository {
                owner: "Open-Equilibrium".into(),
                name: "watershed".into(),
            }],
        )
        .unwrap()
        .remove(0);
    let open_tab = workspace
        .source_tabs(source.clone())
        .unwrap()
        .into_iter()
        .find(|tab| tab.list == BridgeSourceList::PullRequests && tab.name == "Open")
        .unwrap()
        .id;
    let link = format!("liquid://source/{source}/pulls/{open_tab}");
    workspace
        .capabilities_import(
            "This Mac".into(),
            BridgeCapabilities {
                instructions: vec![text("Triage", &format!("Read [Open]({link}).\n"))],
                skills: Vec::new(),
                mcp_servers: Vec::new(),
            },
        )
        .unwrap();

    let tree = workspace.capabilities().unwrap();
    assert_eq!(tree.github_links, [tree.instructions[0].id.clone()]);
    let exported = workspace.capabilities_export().unwrap();
    assert_eq!(
        exported.instructions[0].text,
        "Read [Open](https://github.com/Open-Equilibrium/watershed/pulls?q=is%3Apr+is%3Aopen).\n"
    );
}
