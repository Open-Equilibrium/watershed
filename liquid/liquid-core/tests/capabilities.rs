#![allow(clippy::unwrap_used)]

mod common;

use std::collections::BTreeMap;

use common::*;
use liquid_core::{
    Actor, AgentProfileId, AreaId, BlockId, Capability, CapabilityRef, Created, EntryQuery, Error,
    McpConnects, Mutation, Origin, PageId, PersonId, Request, Template,
};

fn capabilities(workspace: &mut Workspace) -> AreaId {
    let Created::Area(area) = created(workspace, Mutation::CreateCapabilities { id: None }) else {
        panic!("an Area")
    };
    area
}

fn instruction(workspace: &mut Workspace) -> PageId {
    let Created::Page(page) = created(workspace, Mutation::NewInstruction { id: None }) else {
        panic!("a Page")
    };
    page
}

fn skill(workspace: &mut Workspace, name: &str) -> PageId {
    let Created::Page(page) = created(
        workspace,
        Mutation::NewSkill {
            name: name.into(),
            description: "Checks a budget.".into(),
            id: None,
        },
    ) else {
        panic!("a Page")
    };
    page
}

fn add_file(workspace: &mut Workspace, skill: &PageId, path: &str) -> Result<Created, Error> {
    apply(
        workspace,
        Mutation::AddSkillFile {
            skill: skill.clone(),
            path: path.into(),
            page: None,
            code: None,
        },
    )
    .map(|applied| applied.created.unwrap())
}

fn mcp_server(workspace: &mut Workspace, name: &str, connects: McpConnects) -> BlockId {
    let Created::Code(code) = created(
        workspace,
        Mutation::NewMcpServer {
            name: name.into(),
            connects,
            id: None,
        },
    ) else {
        panic!("a Code document")
    };
    code
}

fn rename(workspace: &mut Workspace, item: CapabilityRef, name: &str) -> Result<(), Error> {
    apply(
        workspace,
        Mutation::RenameCapability {
            item,
            name: name.into(),
        },
    )
    .map(|_| ())
}

fn set_text(workspace: &mut Workspace, code: &BlockId, text: &str) -> Result<(), Error> {
    apply(
        workspace,
        Mutation::SetCodeText {
            code: code.clone(),
            text: text.into(),
        },
    )
    .map(|_| ())
}

fn newest_title(workspace: &mut Workspace) -> String {
    workspace
        .entries(&EntryQuery {
            page: None,
            actor: None,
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

type HostSkills<'a> = &'a [(&'a str, Option<&'a [(&'a str, &'a str)]>)];

fn take_over(
    workspace: &mut Workspace,
    host: &str,
    instructions: &[(&str, Option<&str>)],
    skills: HostSkills,
    mcp_servers: &[(&str, Option<&str>)],
) -> Result<(), Error> {
    apply(
        workspace,
        Mutation::TakeOver {
            host: host.into(),
            instructions: instructions
                .iter()
                .map(|(name, text)| ((*name).into(), text.map(Into::into)))
                .collect(),
            skills: skills
                .iter()
                .map(|(name, files)| {
                    let files = files.map(|files| {
                        files
                            .iter()
                            .map(|(path, text)| ((*path).into(), (*text).into()))
                            .collect::<BTreeMap<String, String>>()
                    });
                    ((*name).into(), files)
                })
                .collect(),
            mcp_servers: mcp_servers
                .iter()
                .map(|(name, text)| ((*name).into(), text.map(Into::into)))
                .collect(),
        },
    )
    .map(|_| ())
}

#[test]
fn the_capabilities_area_is_one_fixed_area_outside_the_library() {
    let mut workspace = workspace();
    let library = area(&mut workspace, "Home");
    let fixed = capabilities(&mut workspace);

    assert_eq!(workspace.capabilities().unwrap().unwrap().area, fixed);
    assert!(apply(&mut workspace, Mutation::CreateCapabilities { id: None }).is_err());
    let listed: Vec<AreaId> = workspace
        .areas()
        .unwrap()
        .into_iter()
        .map(|area| area.id)
        .collect();
    assert_eq!(listed, vec![library]);

    let page = instruction(&mut workspace);
    for refused in [
        Mutation::RenameArea {
            area: fixed.clone(),
            name: "Mine".into(),
        },
        Mutation::CreatePage {
            area: fixed.clone(),
            parent: None,
            title: "Loose".into(),
            id: None,
        },
        Mutation::DeletePage { page: page.clone() },
        Mutation::RenamePage {
            page: page.clone(),
            title: "Elsewhere".into(),
        },
    ] {
        assert_eq!(apply(&mut workspace, refused), Err(Error::NotAllowed));
    }
}

#[test]
fn instructions_start_untitled_and_list_in_the_order_hosts_join_them() {
    let mut workspace = workspace();
    capabilities(&mut workspace);
    let first = instruction(&mut workspace);
    instruction(&mut workspace);
    rename(&mut workspace, CapabilityRef::Page(first), "Code review").unwrap();
    instruction(&mut workspace);

    let names: Vec<String> = workspace
        .capabilities()
        .unwrap()
        .unwrap()
        .instructions
        .into_iter()
        .map(|entry| entry.name)
        .collect();
    assert_eq!(names, ["Code review", "Untitled", "Untitled 2"]);
    let exported: Vec<String> = workspace
        .export_capabilities()
        .unwrap()
        .instructions
        .into_keys()
        .collect();
    assert_eq!(exported, ["Code review", "Untitled", "Untitled 2"]);
}

#[test]
fn a_version_preview_of_a_capabilities_page_keeps_its_area() {
    let mut workspace = workspace();
    capabilities(&mut workspace);
    let page = instruction(&mut workspace);
    let point = apply(
        &mut workspace,
        Mutation::RenameCapability {
            item: CapabilityRef::Page(page.clone()),
            name: "Code review".into(),
        },
    )
    .unwrap()
    .action;
    rename(&mut workspace, CapabilityRef::Page(page), "Testing").unwrap();

    let page = workspace.capabilities().unwrap().unwrap().instructions[0]
        .page
        .clone();
    let mut preview = workspace.preview(&page, &point).unwrap();
    let names: Vec<String> = preview
        .capabilities()
        .unwrap()
        .unwrap()
        .instructions
        .into_iter()
        .map(|entry| entry.name)
        .collect();
    assert_eq!(names, ["Code review"]);
}

#[test]
fn names_follow_the_agent_hosts_rules() {
    let mut workspace = workspace();
    capabilities(&mut workspace);
    let budget = skill(&mut workspace, "budget-check");
    for bad in ["Budget", "budget_check", "", &"a".repeat(65)] {
        let refused = apply(
            &mut workspace,
            Mutation::NewSkill {
                name: bad.into(),
                description: "x".into(),
                id: None,
            },
        );
        assert!(refused.is_err(), "{bad:?}");
    }
    assert!(
        apply(
            &mut workspace,
            Mutation::NewSkill {
                name: "budget-check".into(),
                description: "Again.".into(),
                id: None,
            },
        )
        .is_err()
    );
    assert!(rename(&mut workspace, CapabilityRef::Page(budget), "Budget").is_err());

    let page = instruction(&mut workspace);
    for bad in [" Code", "Code ", "Code/review", "Code\\review"] {
        assert!(
            rename(&mut workspace, CapabilityRef::Page(page.clone()), bad).is_err(),
            "{bad:?}"
        );
    }
    rename(
        &mut workspace,
        CapabilityRef::Page(page.clone()),
        "Code review",
    )
    .unwrap();
    let twin = instruction(&mut workspace);
    assert!(
        rename(
            &mut workspace,
            CapabilityRef::Page(twin.clone()),
            "Code review"
        )
        .is_err()
    );
    rename(&mut workspace, CapabilityRef::Page(twin), "Code-review").unwrap();

    assert!(
        apply(
            &mut workspace,
            Mutation::NewMcpServer {
                name: "git hub".into(),
                connects: McpConnects::Command,
                id: None,
            },
        )
        .is_err()
    );
}

#[test]
fn a_skill_holds_markdown_pages_and_code_documents_by_path() {
    let mut workspace = workspace();
    capabilities(&mut workspace);
    let budget = skill(&mut workspace, "budget-check");

    let Created::Page(reference) = add_file(&mut workspace, &budget, "reference.md").unwrap()
    else {
        panic!("a Page")
    };
    let Created::Code(script) =
        add_file(&mut workspace, &budget, "scripts/budget_check.py").unwrap()
    else {
        panic!("a Code document")
    };
    for bad in ["SKILL.md", "../up.py", ".hidden", "scripts", "reference.md"] {
        assert!(add_file(&mut workspace, &budget, bad).is_err(), "{bad:?}");
    }

    let tree = workspace.capabilities().unwrap().unwrap();
    let found = &tree.skills[0];
    assert_eq!(found.name, "budget-check");
    assert_eq!(found.description, "Checks a budget.");
    let files: Vec<(CapabilityRef, String)> = found
        .files
        .iter()
        .map(|file| (file.item.clone(), file.path.clone()))
        .collect();
    assert_eq!(
        files,
        vec![
            (CapabilityRef::Page(reference), "reference.md".into()),
            (
                CapabilityRef::Code(script.clone()),
                "scripts/budget_check.py".into()
            ),
        ]
    );
    set_text(&mut workspace, &script, "print(1)\n").unwrap();
    assert_eq!(workspace.code_text(&script).unwrap(), "print(1)\n");
    assert!(workspace.pages(&tree.area).unwrap().len() == 2);
}

#[test]
fn deleting_a_skill_removes_its_files() {
    let mut workspace = workspace();
    capabilities(&mut workspace);
    let budget = skill(&mut workspace, "budget-check");
    add_file(&mut workspace, &budget, "reference.md").unwrap();
    let Created::Code(script) = add_file(&mut workspace, &budget, "run.sh").unwrap() else {
        panic!("a Code document")
    };

    apply(
        &mut workspace,
        Mutation::DeleteCapability {
            item: CapabilityRef::Page(budget),
        },
    )
    .unwrap();

    let tree = workspace.capabilities().unwrap().unwrap();
    assert!(tree.skills.is_empty());
    assert!(workspace.pages(&tree.area).unwrap().is_empty());
    assert!(workspace.code_text(&script).is_err());
    assert_eq!(
        newest_title(&mut workspace),
        "Deleted the skill “budget-check”"
    );
}

#[test]
fn values_under_env_and_headers_never_enter_the_workspace() {
    let mut workspace = workspace();
    capabilities(&mut workspace);
    let github = mcp_server(&mut workspace, "github", McpConnects::Command);
    let seeded = workspace.code_text(&github).unwrap();
    assert_eq!(
        seeded,
        "{\n  \"command\": \"\",\n  \"args\": [],\n  \"env\": {}\n}\n"
    );
    let remote = mcp_server(&mut workspace, "linear", McpConnects::Url);
    assert_eq!(
        workspace.code_text(&remote).unwrap(),
        "{\n  \"url\": \"https://\",\n  \"headers\": {}\n}\n"
    );

    let kept = "{\"command\": \"gh\", \"env\": {\"GITHUB_TOKEN\": null, \"HOST\": nu";
    set_text(&mut workspace, &github, kept).unwrap();
    for leaking in [
        "{\"command\": \"gh\", \"env\": {\"GITHUB_TOKEN\": \"ghp_s3cret\"}}",
        "{\"command\": \"gh\", \"env\": {\"GITHUB_TOKEN\": \"ghp_s3cr",
        "{\"command\": \"gh\", \"env\": {\"PORT\": 8080}}",
        "{\"command\": \"gh\", \"env\": \"ghp_s3cret\"}",
        "{\"url\": \"https://x\", \"headers\": {\"Authorization\": [\"ghp_s3cret\"]}}",
        "{\"command\": \"gh\", \"\\u0065nv\": {\"GITHUB_TOKEN\": \"ghp_s3cret\"}}",
        "{\"command\": \"gh\", \"env\": {\"GITHUB_TOKEN\": \"ghp_s3cret\"}, \"env\": null}",
        "{\"command\": \"gh\", \"\\u0065nv\": {\"GITHUB_TOKEN\": \"ghp_s3cret\"}, \"env\": null}",
        "{\"command\": \"gh\", \"\\u12\": 1, \"env\": {\"GITHUB_TOKEN\": \"ghp_s3cret\"}}",
        "[\"gh\", [], {\"GITHUB_TOKEN\": \"ghp_s3cret\"}]",
    ] {
        let refused = set_text(&mut workspace, &github, leaking).unwrap_err();
        assert!(!format!("{refused:?}").contains("s3cret"), "{refused:?}");
        assert!(matches!(refused, Error::Refused(_)), "{leaking}");
    }
    assert_eq!(workspace.code_text(&github).unwrap(), kept);
    set_text(
        &mut workspace,
        &github,
        "{\"command\": \"gh\", \"args\": [\"--token\", \"public\"], \"env\": {}}",
    )
    .unwrap();

    take_over(
        &mut workspace,
        "Build server",
        &[],
        &[],
        &[(
            "github",
            Some(
                "{\"command\": \"gh\", \"args\": [], \"env\": {\"GITHUB_TOKEN\": \"ghp_s3cret\"}}",
            ),
        )],
    )
    .unwrap();
    let text = workspace.code_text(&github).unwrap();
    assert!(!text.contains("s3cret"));
    assert!(text.contains("\"GITHUB_TOKEN\": null"));
}

#[test]
fn export_and_take_over_round_trip_markdown_and_front_matter() {
    let mut workspace = workspace();
    capabilities(&mut workspace);
    let review = "Review every change.\n\n- Check the tests\n- Check the docs\n";
    let skill_md = "---\nname: budget-check\ndescription: \"Checks a budget: totals and limits.\"\n---\n\nRun the script before answering.\n";
    let reference = "Budgets close **monthly**.\n";
    let script = "import sys\nprint(sys.argv)\n";
    let server = "{\n  \"args\": [],\n  \"command\": \"gh\",\n  \"env\": {\n    \"GITHUB_TOKEN\": null\n  }\n}";
    take_over(
        &mut workspace,
        "This Mac",
        &[("Code review", Some(review))],
        &[(
            "budget-check",
            Some(&[
                ("SKILL.md", skill_md),
                ("reference.md", reference),
                ("scripts/check.py", script),
            ]),
        )],
        &[("github", Some(server))],
    )
    .unwrap();

    let tree = workspace.capabilities().unwrap().unwrap();
    assert_eq!(tree.instructions[0].name, "Code review");
    assert_eq!(
        tree.skills[0].description,
        "Checks a budget: totals and limits."
    );
    assert_eq!(tree.mcp_servers[0].name, "github.json");

    let exported = workspace.export_capabilities().unwrap();
    assert_eq!(exported.instructions["Code review"], review);
    let files = &exported.skills["budget-check"];
    assert_eq!(files["SKILL.md"], skill_md);
    assert_eq!(files["reference.md"], reference);
    assert_eq!(files["scripts/check.py"], script);
    assert_eq!(exported.mcp_servers["github"], server);
}

#[test]
fn front_matter_keeps_its_other_keys_and_reads_the_description_as_yaml() {
    let cases = [
        (
            "---\nname: review\ndescription: Reviews code.\nlicense: MIT\nallowed-tools: Read Grep\nmetadata:\n  author: ada\n  version: \"1.0\"\n---\n\nRun the checks.\n",
            "Reviews code.",
            None,
        ),
        (
            "---\nname: review\ndescription: >\n  Reviews code\n  in pull requests.\nlicense: MIT\n---\n\nRun the checks.\n",
            "Reviews code in pull requests.",
            None,
        ),
        (
            "---\nname: review\ndescription: 'It''s a lint.'\n---\n\nRun the linter.\n",
            "It's a lint.",
            None,
        ),
        (
            "---\nname: review\ndescription: Reviews code.\n# kept for the host\nlicense: MIT\n---\n\nRun the checks.\n",
            "Reviews code.",
            None,
        ),
        (
            "---\nname: review\ndescription: Lints code. # short form\n---\n\nRun the linter.\n",
            "Lints code.",
            None,
        ),
        (
            "---\n\"name\": review\ndescription: Reviews code.\n---\n\nRun the checks.\n",
            "Reviews code.",
            Some("---\nname: review\ndescription: Reviews code.\n---\n\nRun the checks.\n"),
        ),
        (
            "---\nlicense: MIT\nname: review\ndescription: Reviews code.\n---\n\nRun the checks.\n",
            "Reviews code.",
            Some(
                "---\nname: review\ndescription: Reviews code.\nlicense: MIT\n---\n\nRun the checks.\n",
            ),
        ),
        (
            "---\r\nname: review\r\ndescription: Reviews code.\r\nlicense: MIT\r\n---\r\n\r\nRun the checks.\r\n",
            "Reviews code.",
            Some(
                "---\nname: review\ndescription: Reviews code.\nlicense: MIT\n---\n\nRun the checks.\n",
            ),
        ),
        (
            "---\n---\n\nRun the checks.\n\n---\n\nThen merge.\n",
            "",
            Some(
                "---\nname: review\ndescription: \"\"\n---\n\nRun the checks.\n\n---\n\nThen merge.\n",
            ),
        ),
    ];
    for (skill_md, description, exported) in cases {
        let mut workspace = workspace();
        capabilities(&mut workspace);
        take_over(
            &mut workspace,
            "This Mac",
            &[],
            &[("review", Some(&[("SKILL.md", skill_md)]))],
            &[],
        )
        .unwrap();
        let tree = workspace.capabilities().unwrap().unwrap();
        assert_eq!(tree.skills[0].description, description, "{skill_md}");
        let back = workspace.export_capabilities().unwrap();
        assert_eq!(
            back.skills["review"]["SKILL.md"],
            exported.unwrap_or(skill_md)
        );
    }
}

#[test]
fn an_edited_description_replaces_its_line_and_keeps_the_other_keys() {
    let mut workspace = workspace();
    capabilities(&mut workspace);
    let skill_md = "---\nname: review\ndescription: >\n  Reviews code\n  in pull requests.\n# kept for the host\nlicense: MIT\n---\n\nRun the checks.\n";
    take_over(
        &mut workspace,
        "This Mac",
        &[],
        &[("review", Some(&[("SKILL.md", skill_md)]))],
        &[],
    )
    .unwrap();
    let skill = workspace.capabilities().unwrap().unwrap().skills[0]
        .page
        .clone();
    apply(
        &mut workspace,
        Mutation::SetSkillDescription {
            skill,
            description: "Reviews code.".into(),
        },
    )
    .unwrap();
    let exported = workspace.export_capabilities().unwrap();
    assert_eq!(
        exported.skills["review"]["SKILL.md"],
        "---\nname: review\ndescription: Reviews code.\n# kept for the host\nlicense: MIT\n---\n\nRun the checks.\n"
    );
}

#[test]
fn a_skill_md_too_large_to_hold_is_refused_whatever_its_body() {
    let mut workspace = workspace();
    capabilities(&mut workspace);
    let big = format!(
        "---\nname: review\ndescription: Reviews.\nnotes: {}\n---\n\nRun.\n",
        "x".repeat(300 * 1024)
    );
    let refused = take_over(
        &mut workspace,
        "This Mac",
        &[],
        &[("review", Some(&[("SKILL.md", big.as_str())]))],
        &[],
    );
    assert!(matches!(refused, Err(Error::TooLarge)), "{refused:?}");
}

#[test]
fn a_take_over_at_the_limit_removes_before_it_adds() {
    let mut workspace = workspace();
    capabilities(&mut workspace);
    let names: Vec<String> = (0..256).map(|i| format!("rule-{i:03}")).collect();
    let full: Vec<(&str, Option<&str>)> = names
        .iter()
        .map(|name| (name.as_str(), Some("Text.\n")))
        .collect();
    take_over(&mut workspace, "This Mac", &full, &[], &[]).unwrap();

    take_over(
        &mut workspace,
        "This Mac",
        &[("added", Some("New.\n")), ("rule-255", None)],
        &[],
        &[],
    )
    .unwrap();
    let tree = workspace.capabilities().unwrap().unwrap();
    assert_eq!(tree.instructions.len(), 256);
    assert!(tree.instructions.iter().any(|item| item.name == "added"));
    assert!(!tree.instructions.iter().any(|item| item.name == "rule-255"));
}

#[test]
fn take_over_is_one_history_entry_that_undo_brings_back() {
    let mut workspace = workspace();
    capabilities(&mut workspace);
    take_over(
        &mut workspace,
        "This Mac",
        &[
            ("General", Some("Be brief.\n")),
            ("Code-review", Some("Review.\n")),
            ("Writing-style", Some("Plain words.\n")),
        ],
        &[
            (
                "budget-check",
                Some(&[(
                    "SKILL.md",
                    "---\nname: budget-check\ndescription: Budgets.\n---\n\nBody.\n",
                )]),
            ),
            (
                "release-notes",
                Some(&[(
                    "SKILL.md",
                    "---\nname: release-notes\ndescription: Notes.\n---\n\nBody.\n",
                )]),
            ),
        ],
        &[
            (
                "github",
                Some("{\"command\": \"gh\", \"args\": [], \"env\": {}}"),
            ),
            (
                "calendar",
                Some("{\"url\": \"https://cal\", \"headers\": {}}"),
            ),
        ],
    )
    .unwrap();
    assert_eq!(
        newest_title(&mut workspace),
        "Took over 3 instructions, 2 skills and 2 MCP servers from This Mac"
    );

    take_over(
        &mut workspace,
        "Build server",
        &[],
        &[],
        &[(
            "github",
            Some("{\"command\": \"gh-mcp\", \"args\": [], \"env\": {}}"),
        )],
    )
    .unwrap();
    assert_eq!(
        newest_title(&mut workspace),
        "Took over github.json from Build server"
    );
    let github = workspace.capabilities().unwrap().unwrap().mcp_servers[1]
        .code
        .clone();
    assert!(workspace.code_text(&github).unwrap().contains("gh-mcp"));

    take_over(&mut workspace, "Laptop", &[("General", None)], &[], &[]).unwrap();
    assert_eq!(
        newest_title(&mut workspace),
        "Took over General from Laptop"
    );
    assert_eq!(
        workspace
            .capabilities()
            .unwrap()
            .unwrap()
            .instructions
            .len(),
        2
    );

    assert!(workspace.undo(&owner()).unwrap().is_some());
    assert!(workspace.undo(&owner()).unwrap().is_some());
    assert_eq!(
        workspace
            .capabilities()
            .unwrap()
            .unwrap()
            .instructions
            .len(),
        3
    );
    assert!(!workspace.code_text(&github).unwrap().contains("gh-mcp"));
}

fn agent(workspace: &mut Workspace, thread: &str, area: Option<AreaId>) -> Actor {
    apply(
        workspace,
        Mutation::AllowAgentGrant {
            thread: thread.into(),
            profile: AgentProfileId::new(liquid_core::LIQUID_AI),
            role: Template::CanEdit.id(),
            area,
            expires: None,
        },
    )
    .unwrap();
    Actor::Agent {
        profile: AgentProfileId::new(liquid_core::LIQUID_AI),
        for_person: PersonId::new("benni"),
        thread: thread.into(),
    }
}

fn act(workspace: &mut Workspace, actor: &Actor, mutation: Mutation) -> Result<(), Error> {
    workspace
        .apply(Request {
            actor: actor.clone(),
            origin: Origin::Cli,
            mutation,
        })
        .map(|_| ())
}

fn script(workspace: &mut Workspace) -> BlockId {
    capabilities(workspace);
    let budget = skill(workspace, "budget");
    let Created::Code(code) = add_file(workspace, &budget, "budget_check.py").unwrap() else {
        panic!("a Code document")
    };
    set_text(workspace, &code, "import sys\n\ndef main()\n    return 0\n").unwrap();
    code
}

#[test]
fn an_agent_changes_no_other_capability_and_no_code_outside_its_area() {
    let mut workspace = workspace();
    let code = script(&mut workspace);
    let skill = workspace.capabilities().unwrap().unwrap().skills[0]
        .page
        .clone();
    let tide = agent(&mut workspace, "tide", None);
    for mutation in [
        Mutation::NewInstruction { id: None },
        Mutation::NewMcpServer {
            name: "github".into(),
            connects: McpConnects::Url,
            id: None,
        },
        Mutation::RenameCapability {
            item: CapabilityRef::Code(code.clone()),
            name: "other.py".into(),
        },
        Mutation::SetSkillDescription {
            skill,
            description: "Other.".into(),
        },
        Mutation::DeleteCapability {
            item: CapabilityRef::Code(code.clone()),
        },
        Mutation::TakeOver {
            host: "This Mac".into(),
            instructions: BTreeMap::from([("General".into(), Some("Be brief.\n".into()))]),
            skills: BTreeMap::new(),
            mcp_servers: BTreeMap::new(),
        },
    ] {
        assert_eq!(act(&mut workspace, &tide, mutation), Err(Error::NotAllowed));
    }

    let library = area(&mut workspace, "Library");
    let elsewhere = agent(&mut workspace, "library", Some(library));
    assert!(matches!(
        act(
            &mut workspace,
            &elsewhere,
            Mutation::SetCodeText {
                code,
                text: "print(1)\n".into(),
            },
        ),
        Err(Error::Denied { .. })
    ));
}

#[test]
fn a_denied_change_to_capabilities_names_the_area() {
    let mut workspace = workspace();
    let code = script(&mut workspace);
    apply(
        &mut workspace,
        Mutation::AllowAgentGrant {
            thread: "viewer".into(),
            profile: AgentProfileId::new(liquid_core::LIQUID_AI),
            role: Template::CanView.id(),
            area: None,
            expires: None,
        },
    )
    .unwrap();
    let viewer = Actor::Agent {
        profile: AgentProfileId::new(liquid_core::LIQUID_AI),
        for_person: PersonId::new("benni"),
        thread: "viewer".into(),
    };
    assert_eq!(
        act(
            &mut workspace,
            &viewer,
            Mutation::SetCodeText {
                code,
                text: "print(1)\n".into(),
            },
        ),
        Err(Error::Denied {
            capability: Capability::Apply,
            table: "Capabilities".into(),
        })
    );
}
