#![allow(clippy::unwrap_used)]

mod common;
#[path = "../../../shared/capability-rules/tests/cases.rs"]
mod shared_cases;

use std::collections::BTreeMap;

use common::*;
use liquid_channel::Failure;
use liquid_core::{
    Actor, AreaId, BlockId, Capability, CapabilityRef, CapabilityTree, Changed, Created, Error,
    Grant, McpConnects, Mutation, Origin, PageId, Request, Target, Template,
};
use serde_json::{Value, json};

const ORIGINAL: &str = "import sys\n\ndef main()\n    return 0\n";
const FIXED: &str = "import sys\n\ndef main():\n    return 0\n";
const LEAK: &str = "{\"command\": \"gh\", \"env\": {\"GITHUB_TOKEN\": \"ghp_s3cret\"}}";

fn capabilities() -> (Workspace, AreaId) {
    let mut w = workspace();
    let Created::Area(area) = created(&mut w, Mutation::CreateCapabilities { id: None }) else {
        panic!("an Area")
    };
    (w, area)
}

fn made(w: &mut Workspace, mutation: Mutation) -> Result<CapabilityRef, Error> {
    Ok(match apply(w, mutation)?.created.unwrap() {
        Created::Page(page) => CapabilityRef::Page(page),
        Created::Code(code) => CapabilityRef::Code(code),
        other => panic!("{other:?}"),
    })
}

fn instruction(w: &mut Workspace) -> CapabilityRef {
    made(w, Mutation::NewInstruction { id: None }).unwrap()
}

fn new_skill(name: &str) -> Mutation {
    Mutation::NewSkill {
        name: name.into(),
        description: "Checks a budget.".into(),
        by_name: false,
        id: None,
    }
}

fn new_server(name: &str, connects: McpConnects) -> Mutation {
    Mutation::NewMcpServer {
        name: name.into(),
        connects,
        id: None,
    }
}

fn add_file(skill: &CapabilityRef, path: &str) -> Mutation {
    Mutation::AddSkillFile {
        skill: page_of(skill),
        path: path.into(),
        page: None,
        code: None,
    }
}

fn page_of(item: &CapabilityRef) -> PageId {
    let CapabilityRef::Page(page) = item else {
        panic!("a Page")
    };
    page.clone()
}

fn code_of(item: &CapabilityRef) -> BlockId {
    let CapabilityRef::Code(code) = item else {
        panic!("a Code document")
    };
    code.clone()
}

fn rename(item: &CapabilityRef, name: &str) -> Mutation {
    Mutation::RenameCapability {
        item: item.clone(),
        name: name.into(),
    }
}

fn set_text(code: &BlockId, text: &str) -> Mutation {
    Mutation::SetCodeText {
        code: code.clone(),
        text: text.into(),
    }
}

fn tree(w: &mut Workspace) -> CapabilityTree {
    w.capabilities().unwrap().unwrap()
}

fn names(w: &mut Workspace) -> Vec<String> {
    let instructions = tree(w).instructions.into_iter();
    instructions.map(|entry| entry.name).collect()
}

type Texts<'a> = &'a [(&'a str, Option<&'a str>)];
type Skills<'a> = &'a [(&'a str, &'a [(&'a str, &'a str)])];

fn take_over(host: &str, instructions: Texts, skills: Skills, servers: Texts) -> Mutation {
    let texts = |items: Texts| {
        let owned = items.iter();
        owned
            .map(|(name, text)| ((*name).into(), text.map(Into::into)))
            .collect()
    };
    let files = |files: &[(&str, &str)]| -> BTreeMap<String, String> {
        let owned = files.iter();
        owned
            .map(|(path, text)| ((*path).into(), (*text).into()))
            .collect()
    };
    Mutation::TakeOver {
        host: host.into(),
        instructions: texts(instructions),
        skills: skills
            .iter()
            .map(|(name, held)| ((*name).into(), Some(files(held))))
            .collect(),
        mcp_servers: texts(servers),
        sets: Default::default(),
    }
}

fn script() -> (Workspace, CapabilityRef, BlockId) {
    let (mut w, _) = capabilities();
    let skill = made(&mut w, new_skill("budget")).unwrap();
    let code = code_of(&made(&mut w, add_file(&skill, "budget_check.py")).unwrap());
    apply(&mut w, set_text(&code, ORIGINAL)).unwrap();
    (w, skill, code)
}

fn code_cli(
    w: &mut Workspace,
    actor: &Actor,
    code: &str,
    text: Option<&str>,
) -> Result<(Value, Vec<Changed>), Failure> {
    match text {
        Some(text) => w.cli(
            actor.clone(),
            "code set",
            json!({"code": code, "text": text}),
        ),
        None => w.cli(actor.clone(), "code read", json!({ "code": code })),
    }
}

#[test]
fn the_capabilities_area_is_one_fixed_area_outside_the_library() {
    let (mut w, fixed) = capabilities();
    let library = area(&mut w, "Home");
    assert_eq!(tree(&mut w).area, fixed);
    assert!(apply(&mut w, Mutation::CreateCapabilities { id: None }).is_err());
    let listed: Vec<AreaId> = w.areas().unwrap().into_iter().map(|area| area.id).collect();
    assert_eq!(listed, [library]);

    let page = page_of(&instruction(&mut w));
    for refused in [
        Mutation::RenameArea {
            area: fixed.clone(),
            name: "Mine".into(),
        },
        Mutation::CreatePage {
            table: None,
            area: fixed,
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
        assert_eq!(apply(&mut w, refused), Err(Error::NotAllowed));
    }
    let loose = common::page(&mut w, &listed[0], "Loose");
    for skill in [page, loose] {
        let describe = Mutation::SetSkillDescription {
            skill,
            description: "Loose.".into(),
        };
        assert_eq!(apply(&mut w, describe), Err(Error::WrongKind));
    }
}

#[test]
fn instructions_start_untitled_and_a_version_preview_keeps_the_area() {
    let (mut w, _) = capabilities();
    let first = instruction(&mut w);
    instruction(&mut w);
    let point = apply(&mut w, rename(&first, "Code review")).unwrap().action;
    instruction(&mut w);
    let expected = ["Code review", "Untitled", "Untitled 2"];
    assert_eq!(names(&mut w), expected);
    let exported = w.export_capabilities().unwrap().instructions;
    assert!(exported.into_keys().eq(expected));

    apply(&mut w, rename(&first, "Testing")).unwrap();
    let mut preview = w.preview(&page_of(&first), &point).unwrap();
    let before = preview.capabilities().unwrap().unwrap().instructions;
    assert_eq!(before[0].name, "Code review");
}

#[test]
fn names_and_paths_follow_the_agent_hosts_rules() {
    let (mut w, _) = capabilities();
    let skill = made(&mut w, new_skill("budget-check")).unwrap();
    let server = made(&mut w, new_server("github", McpConnects::Url)).unwrap();
    let page = instruction(&mut w);
    let twin = instruction(&mut w);
    apply(&mut w, rename(&page, "Code review")).unwrap();
    apply(&mut w, rename(&twin, "Code-review")).unwrap();
    let reference = made(&mut w, add_file(&skill, "reference.md")).unwrap();
    let script = made(&mut w, add_file(&skill, "scripts/budget_check.py")).unwrap();
    apply(&mut w, rename(&script, "scripts/check.py")).unwrap();

    let long = "a".repeat(65);
    let bad_skills = ["Budget", "budget_check", "", &long, "budget-check"];
    let bad_pages = [" Code", "Code ", "Code/review", "Code\\review", ""];
    let bad_files = [
        "SKILL.md",
        "../up.py",
        ".hidden",
        "scripts",
        "reference.md",
        "scripts/check.py/x",
    ];
    let attempts = (bad_skills.iter().map(|name| new_skill(name)))
        .chain([rename(&skill, "Budget"), rename(&twin, "Code review")])
        .chain(bad_pages.iter().map(|name| rename(&page, name)))
        .chain(["GitHub", "t3-code", "github"].map(|name| new_server(name, McpConnects::Command)))
        .chain([rename(&server, "GitHub")])
        .chain(bad_files.iter().map(|path| add_file(&skill, path)))
        .chain([
            rename(&reference, "scripts/check.py"),
            rename(&script, "a.md"),
        ]);
    for attempt in attempts {
        let shown = format!("{attempt:?}");
        assert!(apply(&mut w, attempt).is_err(), "{shown}");
    }

    let found = tree(&mut w);
    assert_eq!(found.skills[0].description, "Checks a budget.");
    assert_eq!(found.mcp_servers[0].name, "github.json");
    let files = found.skills[0].files.iter();
    let files: Vec<_> = files.map(|file| (&file.item, file.path.as_str())).collect();
    assert_eq!(
        files,
        [(&reference, "reference.md"), (&script, "scripts/check.py")]
    );

    apply(&mut w, Mutation::DeleteCapability { item: skill }).unwrap();
    assert!(tree(&mut w).skills.is_empty());
    assert_eq!(w.pages(&found.area).unwrap().len(), 2);
    assert!(w.code_text(&code_of(&script)).is_err());
    assert_eq!(entries(&mut w)[0].title, "Deleted the skill “budget-check”");
}

#[test]
fn a_file_name_is_unique_in_its_skill_and_a_skill_name_among_all_skills() {
    let (mut w, first, code) = script();
    let second = made(&mut w, new_skill("report")).unwrap();
    let file = made(&mut w, add_file(&second, "check.py")).unwrap();
    apply(&mut w, rename(&file, "budget_check.py")).unwrap();
    let found = tree(&mut w).skills;
    assert!(
        found
            .iter()
            .all(|skill| skill.files[0].path == "budget_check.py")
    );

    let deletion = apply(
        &mut w,
        Mutation::DeleteCapability {
            item: first.clone(),
        },
    )
    .unwrap();
    let twin = made(&mut w, new_skill("budget")).unwrap();
    w.revert(&owner(), &[deletion.action]).unwrap();
    assert_eq!(w.code_text(&code).unwrap(), ORIGINAL);
    let taken = Error::Refused("Another skill has that name.".into());
    for skill in [&first, &twin] {
        assert_eq!(apply(&mut w, rename(skill, "budget")), Err(taken.clone()));
    }
}

#[test]
fn files_of_one_name_are_told_apart_in_the_order_they_were_made() {
    let (mut w, _) = capabilities();
    let ids = ["f", "8", "0"].map(|digit| digit.repeat(32));
    for (skill, id) in ["one", "two", "three"].iter().zip(&ids) {
        let skill = made(&mut w, new_skill(skill)).unwrap();
        let add = Mutation::AddSkillFile {
            skill: page_of(&skill),
            path: "same.py".into(),
            page: None,
            code: BlockId::parse(id),
        };
        apply(&mut w, add).unwrap();
    }
    let reader = scribe(&mut w, Template::CanView);
    let failure = code_cli(&mut w, &reader, "same.py", None).unwrap_err();
    assert_eq!(failure.code, "ambiguous");
    assert!(failure.error.contains(&ids.join(", ")), "{}", failure.error);
}

#[test]
fn values_under_env_and_headers_never_enter_the_workspace() {
    let (mut w, _) = capabilities();
    let mut server = |name: &str, connects, seed: &str| {
        let code = code_of(&made(&mut w, new_server(name, connects)).unwrap());
        assert_eq!(w.code_text(&code).unwrap(), seed);
        code
    };
    let command = "{\n  \"command\": \"\",\n  \"args\": [],\n  \"env\": {}\n}\n";
    let url = "{\n  \"url\": \"https://\",\n  \"headers\": {}\n}\n";
    server("linear", McpConnects::Url, url);
    let github = server("github", McpConnects::Command, command);

    let kept = "{\"command\": \"gh\", \"env\": {\"GITHUB_TOKEN\": null, \"HOST\": nu";
    apply(&mut w, set_text(&github, kept)).unwrap();
    for leaking in [
        LEAK,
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
        let refused = apply(&mut w, set_text(&github, leaking)).unwrap_err();
        assert!(!format!("{refused:?}").contains("s3cr"), "{refused:?}");
        assert!(matches!(refused, Error::Refused(_)), "{leaking}");
    }
    let suggest = Grant {
        target: Target::Workspace,
        allows: SUGGEST,
    };
    let actor = scribe(&mut w, Template::CanEdit);
    let suggest = role(&mut w, vec![suggest], Vec::new());
    for proposes in [false, true] {
        if proposes {
            allow_role(&mut w, suggest.clone());
        }
        let failure = code_cli(&mut w, &actor, github.as_str(), Some(LEAK)).unwrap_err();
        assert_eq!(failure.code, "refused");
        assert!(!failure.error.contains("s3cret"));
        assert!(w.proposals().unwrap().is_empty());
        assert_eq!(w.code_text(&github).unwrap(), kept);
    }
    let public = "{\"command\": \"gh\", \"args\": [\"--token\", \"public\"], \"env\": {}}";
    apply(&mut w, set_text(&github, public)).unwrap();

    let servers = [("github", Some(LEAK)), ("fresh", Some(LEAK))];
    apply(&mut w, take_over("Build server", &[], &[], &servers)).unwrap();
    for (_, text) in w.export_capabilities().unwrap().mcp_servers {
        assert!(!text.contains("s3cret"));
    }
    let text = w.code_text(&github).unwrap();
    assert!(text.contains("\"GITHUB_TOKEN\": null"));
}

#[test]
fn a_taken_over_skill_keeps_its_front_matter_and_reads_its_description_as_yaml() {
    let skill_md = |head: &str| format!("---\n{head}---\n\nRun the checks.\n");
    let same = |head: &str, description: &'static str| (skill_md(head), description, None);
    let license = "name: review\ndescription: Reviews code.\nlicense: MIT\n";
    let cases = [
        same(
            "name: review\ndescription: Reviews code.\nlicense: MIT\nallowed-tools: Read Grep\nmetadata:\n  author: ada\n  version: \"1.0\"\n",
            "Reviews code.",
        ),
        same(
            "name: review\ndescription: >\n  Reviews code\n  in pull requests.\nlicense: MIT\n",
            "Reviews code in pull requests.",
        ),
        same(
            "name: review\ndescription: 'It''s a lint.'\n",
            "It's a lint.",
        ),
        same(
            "name: review\ndescription: 'It''s a '' # lint.' # short form\n",
            "It's a ' # lint.",
        ),
        same(
            "name: review\ndescription: Reviews code.\n# kept for the host\nlicense: MIT\n",
            "Reviews code.",
        ),
        same(
            "name: review\ndescription: Lints code. # short form\n",
            "Lints code.",
        ),
        (
            skill_md("license: MIT\n\"name\": review\ndescription: Reviews code.\n"),
            "Reviews code.",
            Some(skill_md(license)),
        ),
        (
            skill_md(license).replace('\n', "\r\n"),
            "Reviews code.",
            Some(skill_md(license)),
        ),
        (
            "---\n---\n\nRun the checks.\n\n---\n\nThen merge.\n".into(),
            "",
            Some(skill_md("name: review\ndescription: \"\"\n") + "\n---\n\nThen merge.\n"),
        ),
    ];
    for (given, description, exported) in cases {
        let (mut w, _) = capabilities();
        let skills: Skills = &[("review", &[("SKILL.md", &given)])];
        apply(&mut w, take_over("This Mac", &[], skills, &[])).unwrap();
        assert_eq!(tree(&mut w).skills[0].description, description, "{given}");
        let back = w.export_capabilities().unwrap();
        assert_eq!(back.skills["review"]["SKILL.md"], exported.unwrap_or(given));
    }

    let (mut w, _) = capabilities();
    let kept = "# kept for the host\nlicense: MIT\n";
    let given = skill_md(&format!(
        "name: review\ndescription: >\n  Reviews code\n  in pull requests.\n{kept}"
    ));
    let skills: Skills = &[("review", &[("SKILL.md", &given)])];
    apply(&mut w, take_over("This Mac", &[], skills, &[])).unwrap();
    let edit = Mutation::SetSkillDescription {
        skill: tree(&mut w).skills[0].page.clone(),
        description: "Reviews code.".into(),
    };
    apply(&mut w, edit).unwrap();
    assert_eq!(
        w.export_capabilities().unwrap().skills["review"]["SKILL.md"],
        skill_md(&format!("name: review\ndescription: Reviews code.\n{kept}"))
    );
}

#[test]
fn an_exported_description_is_valid_yaml_that_reads_back_the_same() {
    for description in [
        "Says \"now\" # and later.",
        "Ends with \\\" # not here.",
        "Lists\tcolumns.",
        "Splits\u{b}lines.",
    ] {
        let (mut w, _) = capabilities();
        let new = Mutation::NewSkill {
            name: "review".into(),
            description: description.into(),
            by_name: false,
            id: None,
        };
        made(&mut w, new).unwrap();
        let text = w.export_capabilities().unwrap().skills["review"]["SKILL.md"].clone();
        assert!(text.lines().all(|line| !line.contains(char::is_control)));
        let (mut w, _) = capabilities();
        let skills: Skills = &[("review", &[("SKILL.md", &text)])];
        apply(&mut w, take_over("This Mac", &[], skills, &[])).unwrap();
        assert_eq!(tree(&mut w).skills[0].description, description);
    }
}

#[test]
fn a_skill_called_by_name_says_so_in_its_file_and_the_choice_can_change() {
    let (mut w, _) = capabilities();
    let skill = |by_name| Mutation::NewSkill {
        name: "ship".into(),
        description: "Ships it.".into(),
        by_name,
        id: None,
    };
    made(&mut w, skill(true)).unwrap();
    let file = |w: &mut Workspace| {
        let skills = w.export_capabilities().unwrap().skills;
        skills["ship"]["SKILL.md"].trim_end().to_owned()
            + "
"
    };
    let head = "---\nname: ship\ndescription: Ships it.\n";
    assert!(tree(&mut w).skills[0].by_name);
    assert_eq!(
        file(&mut w),
        format!("{head}disable-model-invocation: true\n---\n")
    );

    let page = tree(&mut w).skills[0].page.clone();
    let choose = |by_name| Mutation::SetSkillByName {
        skill: page.clone(),
        by_name,
    };
    apply(&mut w, choose(false)).unwrap();
    assert!(!tree(&mut w).skills[0].by_name);
    assert_eq!(file(&mut w), format!("{head}---\n"));
    let title = |w: &mut Workspace| entries(w)[0].title.clone();
    assert_eq!(title(&mut w), "Set the skill “ship” for agents to use");

    let written =
        |value: &str| format!("{head}disable-model-invocation: {value}\nlicense: MIT\n---\n");
    for (value, by_name) in [("'yes' # mine", true), ("false", false), ("1", true)] {
        let given = written(value);
        let skills: Skills = &[("ship", &[("SKILL.md", &given)])];
        apply(&mut w, take_over("This Mac", &[], skills, &[])).unwrap();
        assert_eq!(tree(&mut w).skills[0].by_name, by_name, "{value}");
        let same = apply(&mut w, choose(by_name));
        assert!(matches!(same, Err(Error::NoChange)), "{value}");
        assert_eq!(file(&mut w), given);
        apply(&mut w, choose(!by_name)).unwrap();
        let line = if by_name {
            ""
        } else {
            "disable-model-invocation: true\n"
        };
        assert_eq!(file(&mut w), format!("{head}license: MIT\n{line}---\n"));
    }

    let instruction = instruction(&mut w);
    let refused = apply(
        &mut w,
        Mutation::SetSkillByName {
            skill: page_of(&instruction),
            by_name: true,
        },
    );
    assert!(matches!(refused, Err(Error::WrongKind)));
}

#[test]
fn take_overs_round_trip_as_one_history_entry_each_that_undo_brings_back() {
    let (mut w, _) = capabilities();
    let review = "Review every change.\n\n- Check the tests\n- Check the docs\n";
    let skill_md = "---\nname: budget-check\ndescription: \"Checks a budget: totals and limits.\"\n---\n\nRun the script before answering.\n";
    let server = "{\n  \"args\": [],\n  \"command\": \"gh\",\n  \"env\": {\n    \"GITHUB_TOKEN\": null\n  }\n}";
    let files = [
        ("SKILL.md", skill_md),
        ("reference.md", "Budgets close **monthly**.\n"),
        ("scripts/check.py", "import sys\nprint(sys.argv)\n"),
    ];
    let instructions = [("Code review", Some(review)), ("General", Some("Brief.\n"))];
    let skills: Skills = &[("budget-check", &files)];
    let first = take_over(
        "This Mac",
        &instructions,
        skills,
        &[("github", Some(server))],
    );
    apply(&mut w, first).unwrap();
    let title = "Took over 2 instructions, 1 skill and 1 MCP server from “This Mac”";
    assert_eq!(entries(&mut w)[0].title, title);
    let exported = w.export_capabilities().unwrap();
    assert_eq!(exported.instructions["Code review"], review);
    let held = exported.skills["budget-check"].iter();
    assert!(
        held.map(|(path, text)| (path.as_str(), text.as_str()))
            .eq(files)
    );
    assert_eq!(exported.mcp_servers["github"], server);

    let newer = Some("{\"command\": \"gh-mcp\", \"args\": [], \"env\": {}}");
    let updates: [(_, Skills, Texts, Texts); 3] = [
        ("github.json", &[], &[], &[("github", newer)]),
        ("budget-check", &[("budget-check", &files[..2])], &[], &[]),
        ("General", &[], &[("General", None)], &[]),
    ];
    for (changed, skills, instructions, servers) in updates {
        apply(&mut w, take_over("Laptop", instructions, skills, servers)).unwrap();
        let title = format!("Took over “{changed}” from “Laptop”");
        assert_eq!(entries(&mut w)[0].title, title);
    }
    let after = w.export_capabilities().unwrap();
    assert!(after.mcp_servers["github"].contains("gh-mcp"));
    assert_eq!(after.skills["budget-check"].len(), 2);
    assert_eq!(names(&mut w), ["Code review"]);
    for _ in 0..3 {
        assert!(w.undo(&owner()).unwrap().is_some());
    }
    assert_eq!(w.export_capabilities().unwrap(), exported);
}

#[test]
fn undoing_replacements_of_one_text_step_by_step_brings_back_each_text() {
    let (mut w, _) = capabilities();
    let servers = [
        json!({"command": "mail-mcp", "args": []}),
        json!({"command": "other-mcp", "args": ["stdio"]}),
        json!({"url": "https://example.org"}),
        json!({"command": "mail", "args": []}),
    ];
    let mut held = Vec::new();
    for server in servers {
        let text = &format!("{server:#}")[..];
        let taken = take_over("Laptop", &[], &[], &[("github", Some(text))]);
        apply(&mut w, taken).unwrap();
        let code = tree(&mut w).mcp_servers[0].code.clone();
        let kept = w.code_text(&code).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&kept).unwrap(), server);
        held.push((code, kept));
    }
    let reads = |w: &mut Workspace, step: usize| {
        let (code, text) = &held[step];
        assert_eq!(w.code_text(code).unwrap(), *text, "at {step}");
    };
    for step in [2, 1, 0] {
        w.undo(&owner()).unwrap().unwrap();
        reads(&mut w, step);
    }
    for step in [1, 2, 3] {
        w.redo(&owner()).unwrap().unwrap();
        reads(&mut w, step);
    }
    for step in [2, 1] {
        w.undo(&owner()).unwrap().unwrap();
        reads(&mut w, step);
    }
}

#[test]
fn a_take_over_announces_each_kind_in_turn_and_a_new_server_once() {
    let (mut w, _) = capabilities();
    let server = [("github", Some("{\"command\": \"gh\"}"))];
    let added = apply(&mut w, take_over("This Mac", &[], &[], &server)).unwrap();
    let announced = added.changed.iter();
    assert_eq!(
        announced.filter(|c| **c == Changed::Capabilities).count(),
        1,
        "{:?}",
        added.changed
    );

    let general = [("General", Some("Be brief.\n"))];
    let gone = [("github", None)];
    let swapped = apply(&mut w, take_over("This Mac", &general, &[], &gone)).unwrap();
    assert!(
        matches!(
            swapped.changed[..],
            [
                Changed::Capabilities,
                ..,
                Changed::Block(..),
                Changed::Pages(_)
            ]
        ),
        "{:?}",
        swapped.changed
    );
}

#[test]
fn a_take_over_removes_before_it_adds_and_refuses_large_texts_and_outside_paths() {
    let (mut w, _) = capabilities();
    let rules: Vec<String> = (0..256).map(|i| format!("rule-{i:03}")).collect();
    let full: Vec<_> = rules
        .iter()
        .map(|name| (name.as_str(), Some("Text.\n")))
        .collect();
    apply(&mut w, take_over("This Mac", &full, &[], &[])).unwrap();
    let one_more = take_over("This Mac", &[("added", Some("New.\n"))], &[], &[]);
    for refused in [one_more, Mutation::NewInstruction { id: None }] {
        assert!(reason(apply(&mut w, refused)).contains("256 instructions"));
    }
    let swap = [("added", Some("New.\n")), ("rule-255", None)];
    apply(&mut w, take_over("This Mac", &swap, &[], &[])).unwrap();
    let held = names(&mut w);
    assert_eq!(held.len(), 256);
    assert!(held.contains(&"added".into()) && !held.contains(&"rule-255".into()));

    let notes = "x".repeat(300 * 1024);
    let big = format!("---\nname: review\ndescription: R.\nnotes: {notes}\n---\n\nRun.\n");
    let skills: Skills = &[("review", &[("SKILL.md", &big)])];
    let refused = apply(&mut w, take_over("This Mac", &[], skills, &[]));
    assert!(reason(refused).contains("SKILL.md is too large"));
    let skill_md = "---\nname: tool\ndescription: T.\n---\n\nRun.\n";
    for (path, fine) in [
        ("../up.py", false),
        ("/etc/up.py", false),
        ("a/up.py", true),
    ] {
        let files = [("SKILL.md", skill_md), (path, "x")];
        let taken = apply(&mut w, take_over("This Mac", &[], &[("tool", &files)], &[]));
        assert_eq!(taken.is_ok(), fine, "{path}: {taken:?}");
    }
}

#[test]
fn an_agent_changes_only_code_it_may_apply_to() {
    let (mut w, skill, code) = script();
    let library = area(&mut w, "Library");
    let item = CapabilityRef::Code(code.clone());
    let editor = scribe(&mut w, Template::CanEdit);
    let act = |w: &mut Workspace, actor: &Actor, mutation| {
        w.apply(Request {
            actor: actor.clone(),
            origin: Origin::Cli,
            mutation,
        })
    };
    for mutation in [
        Mutation::NewInstruction { id: None },
        new_server("github", McpConnects::Url),
        rename(&item, "other.py"),
        Mutation::SetSkillDescription {
            skill: page_of(&skill),
            description: "Other.".into(),
        },
        Mutation::DeleteCapability { item },
        take_over("This Mac", &[("General", Some("Be brief.\n"))], &[], &[]),
    ] {
        assert_eq!(act(&mut w, &editor, mutation), Err(Error::NotAllowed));
    }
    for (template, area) in [
        (Template::CanEdit, Some(library)),
        (Template::CanView, None),
    ] {
        let readable = area.is_none();
        allow_grant(&mut w, "t", template, area, None);
        let refused = Err(Error::Denied {
            capability: Capability::Apply,
            table: if readable { "Capabilities" } else { "" }.into(),
        });
        assert_eq!(act(&mut w, &editor, set_text(&code, FIXED)), refused);
        let read = code_cli(&mut w, &editor, code.as_str(), None);
        let set = code_cli(&mut w, &editor, code.as_str(), Some(FIXED)).unwrap_err();
        if readable {
            assert_eq!(read.unwrap().0["text"], ORIGINAL);
            assert_eq!(set.code, "denied");
        } else {
            assert_eq!(read.unwrap_err().code, "not_found");
            assert_eq!(set.code, "not_found");
        }
        assert_eq!(w.code_text(&code).unwrap(), ORIGINAL);
        assert!(w.code_reviews().unwrap().is_empty());
    }
}

#[test]
fn an_agents_code_set_is_a_review_change_the_person_keeps_or_reverts() {
    let (mut w, _, code) = script();
    let tide = scribe(&mut w, Template::CanEdit);
    let reference = format!("liquid://code/{code}");
    for given in [code.as_str(), &reference] {
        let (read, _) = code_cli(&mut w, &tide, given, None).unwrap();
        let expected = json!({
            "code": code.to_string(), "name": "budget_check.py", "text": ORIGINAL
        });
        assert_eq!(read, expected);
    }
    for given in ["liquid://code/nothing", "0".repeat(32).as_str()] {
        let failure = code_cli(&mut w, &tide, given, None).unwrap_err();
        assert_eq!(failure.code, "not_found", "{given}");
    }

    for (given, keeps) in [(code.as_str(), false), (&reference, true)] {
        assert!(w.code_reviews().unwrap().is_empty());
        let (answer, changed) = code_cli(&mut w, &tide, given, Some(FIXED)).unwrap();
        assert!(answer["action"].is_string() && answer.get("proposal").is_none());
        assert!(changed.contains(&Changed::Capabilities));
        assert_eq!(w.code_text(&code).unwrap(), FIXED);
        let reviews = w.code_reviews().unwrap();
        assert_eq!(reviews.len(), 1);
        assert_eq!((&reviews[0].code, reviews[0].line), (&code, 3));
        let action = [reviews[0].action.clone()];
        if keeps {
            w.keep(&owner(), &action).unwrap();
        } else {
            w.revert(&owner(), &action).unwrap();
            assert_eq!(w.code_text(&code).unwrap(), ORIGINAL);
        }
    }
    assert!(w.code_reviews().unwrap().is_empty());
    assert_eq!(w.code_text(&code).unwrap(), FIXED);
}

fn taking(skills: &shared_cases::Skills) -> Mutation {
    let skills = skills.iter();
    Mutation::TakeOver {
        host: "Laptop".into(),
        instructions: BTreeMap::new(),
        skills: skills
            .map(|(name, files)| (name.clone(), Some(files.clone())))
            .collect(),
        mcp_servers: BTreeMap::new(),
        sets: Default::default(),
    }
}

fn reason<T: std::fmt::Debug>(refused: Result<T, Error>) -> String {
    match refused {
        Err(Error::Refused(reason)) => reason,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_take_over_accepts_and_refuses_the_skills_a_host_does_and_says_why() {
    for (skills, refused) in shared_cases::cases() {
        let shown: Vec<_> = skills.keys().take(3).collect();
        let (mut w, _) = capabilities();
        let taken = apply(&mut w, taking(&skills));
        let Some(why) = refused else {
            assert!(taken.is_ok(), "{shown:?}: {taken:?}");
            continue;
        };
        let reason = reason(taken);
        assert!(reason.contains(why), "{shown:?}: {reason} lacks {why}");
        assert!(tree(&mut w).skills.is_empty());
    }
    for (line, by_name) in shared_cases::called_by_name() {
        let (mut w, _) = capabilities();
        let text = format!("---\nname: ship\n{line}\n---\n");
        let skills: Skills = &[("ship", &[("SKILL.md", &text)])];
        apply(&mut w, take_over("Laptop", &[], skills, &[])).unwrap();
        assert_eq!(tree(&mut w).skills[0].by_name, by_name, "{line}");
        let sent = &w.export_capabilities().unwrap().skills["ship"]["SKILL.md"];
        let written = sent.contains("\ndisable-model-invocation:true");
        assert!(!written, "{sent}");
    }
}

#[test]
fn a_skill_no_host_could_tell_from_another_is_refused_and_both_are_named() {
    let (mut w, _) = capabilities();
    made(&mut w, new_skill("review")).unwrap();
    let twin = shared_cases::Skills::from([(
        "Review".to_owned(),
        [("SKILL.md".to_owned(), "Look.\n".to_owned())].into(),
    )]);
    let refused = reason(apply(&mut w, taking(&twin)));
    assert!(refused.contains("review") && refused.contains("Review"));
    for own in ["liquid-tables", "Liquid-Tables"] {
        let own = [(own.to_owned(), twin["Review"].clone())].into();
        let refused = reason(apply(&mut w, taking(&own)));
        assert!(refused.contains("Liquid's own skill"), "{refused}");
    }
    assert!(reason(apply(&mut w, new_skill("liquid-apps"))).contains("liquid-apps"));
    assert_eq!(tree(&mut w).skills.len(), 1);
    let (mut w, _) = capabilities();
    apply(&mut w, taking(&twin)).unwrap();
    let refused = reason(apply(&mut w, new_skill("review")));
    assert!(refused.contains("Review and review"), "{refused}");
}

#[test]
fn an_undo_that_leaves_two_of_one_name_stops_what_is_sent_until_one_is_gone() {
    let (mut w, _) = capabilities();
    let skill = made(&mut w, new_skill("deploy")).unwrap();
    let brief = [("General", Some("Be brief.\n"))];
    for (new, name) in [
        (new_skill("review"), "review"),
        (Mutation::NewInstruction { id: None }, "Untitled"),
        (new_server("github", McpConnects::Url), "github"),
        (add_file(&skill, "check.py"), "check.py"),
    ] {
        let item = made(&mut w, new.clone()).unwrap();
        let deletion = apply(&mut w, Mutation::DeleteCapability { item }).unwrap();
        let twin = made(&mut w, new).unwrap();
        w.revert(&owner(), &[deletion.action]).unwrap();
        let stopped = reason(w.export_capabilities());
        assert!(stopped.contains(name), "{stopped}");
        apply(&mut w, take_over("Laptop", &brief, &[], &[])).unwrap();
        apply(&mut w, Mutation::DeleteCapability { item: twin }).unwrap();
        assert!(w.export_capabilities().is_ok(), "{name}");
        apply(&mut w, take_over("Laptop", &[("General", None)], &[], &[])).unwrap();
    }
}

#[test]
fn a_take_over_that_passes_the_limit_of_all_texts_leaves_the_workspace_as_it_was() {
    let (mut w, _) = capabilities();
    let full = "x".repeat(256 * 1024);
    let half = |name: &str| {
        let texts = (0..17).map(|at| (format!("{at}.txt"), full.clone()));
        let own = ("SKILL.md".to_owned(), "Look.\n".to_owned());
        shared_cases::Skills::from([(name.to_owned(), texts.chain([own]).collect())])
    };
    apply(&mut w, taking(&half("first"))).unwrap();
    let refused = reason(apply(&mut w, taking(&half("second"))));
    assert!(refused.contains("8 MiB"), "{refused}");
    let held = w.export_capabilities().unwrap().skills;
    assert!(held.into_keys().eq(["first"]));
}
