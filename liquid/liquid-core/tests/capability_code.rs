#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Actor, AgentProfileId, Allows, AreaId, BlockId, Changed, Created, Grant, McpConnects, Mutation,
    RoleId, RoleSetup, Sensitive, Target, Template,
};
use serde_json::{Value, json};

const ORIGINAL: &str = "import sys\n\ndef main()\n    return 0\n";
const FIXED: &str = "import sys\n\ndef main():\n    return 0\n";

fn script(workspace: &mut Workspace) -> BlockId {
    created(workspace, Mutation::CreateCapabilities { id: None });
    let Created::Page(skill) = created(
        workspace,
        Mutation::NewSkill {
            name: "budget".into(),
            description: "Checks a budget.".into(),
            id: None,
        },
    ) else {
        panic!("a Page")
    };
    let Created::Code(code) = created(
        workspace,
        Mutation::AddSkillFile {
            skill,
            path: "budget_check.py".into(),
            page: None,
            code: None,
        },
    ) else {
        panic!("a Code document")
    };
    apply(
        workspace,
        Mutation::SetCodeText {
            code: code.clone(),
            text: ORIGINAL.into(),
        },
    )
    .unwrap();
    code
}

fn agent(workspace: &mut Workspace, thread: &str, role: RoleId, area: Option<AreaId>) -> Actor {
    apply(
        workspace,
        Mutation::AllowAgentGrant {
            thread: thread.into(),
            profile: AgentProfileId::new("scribe"),
            role,
            area,
            expires: None,
        },
    )
    .unwrap();
    workspace
        .agent_actor(
            thread,
            Some(&AgentProfileId::new("scribe")),
            &mut Vec::new(),
        )
        .unwrap()
}

fn set(code: &BlockId, text: &str) -> Value {
    json!({"code": code.to_string(), "text": text})
}

#[test]
fn an_agent_reads_a_code_document_by_its_id_or_its_reference() {
    let mut workspace = workspace();
    let code = script(&mut workspace);
    let tide = agent(&mut workspace, "tide", Template::CanEdit.id(), None);

    let (by_id, _) = workspace
        .cli(tide.clone(), "code read", json!({"code": code.to_string()}))
        .unwrap();
    assert_eq!(by_id["code"], code.to_string());
    assert_eq!(by_id["name"], "budget_check.py");
    assert_eq!(by_id["text"], ORIGINAL);

    let (by_reference, _) = workspace
        .cli(
            tide,
            "code read",
            json!({"code": format!("liquid://code/{code}")}),
        )
        .unwrap();
    assert_eq!(by_reference, by_id);
}

#[test]
fn a_code_document_the_agent_cannot_read_is_not_found() {
    let mut workspace = workspace();
    let code = script(&mut workspace);
    let library = area(&mut workspace, "Library");
    let elsewhere = agent(
        &mut workspace,
        "library",
        Template::CanEdit.id(),
        Some(library),
    );
    let failure = workspace
        .cli(elsewhere, "code read", json!({"code": code.to_string()}))
        .unwrap_err();
    assert_eq!(failure.code, "not_found");

    let tide = agent(&mut workspace, "tide", Template::CanEdit.id(), None);
    let zeros = "0".repeat(32);
    for given in ["liquid://code/nothing", zeros.as_str()] {
        let failure = workspace
            .cli(tide.clone(), "code read", json!({"code": given}))
            .unwrap_err();
        assert_eq!(failure.code, "not_found", "{given}");
    }
}

#[test]
fn an_agents_code_set_is_a_review_change_the_person_keeps_or_reverts() {
    let mut workspace = workspace();
    let code = script(&mut workspace);
    assert!(workspace.code_reviews().unwrap().is_empty());
    let tide = agent(&mut workspace, "tide", Template::CanEdit.id(), None);

    let (answer, changed) = workspace
        .cli(tide.clone(), "code set", set(&code, FIXED))
        .unwrap();
    assert!(answer["action"].is_string());
    assert!(answer.get("proposal").is_none());
    assert!(changed.contains(&Changed::Capabilities));
    assert_eq!(workspace.code_text(&code).unwrap(), FIXED);
    let reviews = workspace.code_reviews().unwrap();
    let [review] = reviews.as_slice() else {
        panic!("one review change, got {reviews:?}")
    };
    assert_eq!((&review.code, review.line), (&code, 3));
    let action = review.action.clone();

    workspace
        .revert(&owner(), std::slice::from_ref(&action))
        .unwrap();
    assert!(workspace.code_reviews().unwrap().is_empty());
    assert_eq!(workspace.code_text(&code).unwrap(), ORIGINAL);

    workspace
        .cli(
            tide,
            "code set",
            json!({"code": format!("liquid://code/{code}"), "text": FIXED}),
        )
        .unwrap();
    let kept = workspace.code_reviews().unwrap()[0].action.clone();
    workspace.keep(&owner(), &[kept]).unwrap();
    assert!(workspace.code_reviews().unwrap().is_empty());
    assert_eq!(workspace.code_text(&code).unwrap(), FIXED);
}

#[test]
fn a_role_that_cannot_apply_to_the_capabilities_reads_but_cannot_set_code() {
    let mut workspace = workspace();
    let code = script(&mut workspace);
    let viewer = agent(&mut workspace, "viewer", Template::CanView.id(), None);

    let (read, _) = workspace
        .cli(
            viewer.clone(),
            "code read",
            json!({"code": code.to_string()}),
        )
        .unwrap();
    assert_eq!(read["text"], ORIGINAL);

    let failure = workspace
        .cli(viewer, "code set", set(&code, FIXED))
        .unwrap_err();
    assert_eq!(failure.code, "denied");
    assert_eq!(workspace.code_text(&code).unwrap(), ORIGINAL);
    assert!(workspace.code_reviews().unwrap().is_empty());
}

fn mcp_server(workspace: &mut Workspace) -> BlockId {
    created(workspace, Mutation::CreateCapabilities { id: None });
    let Created::Code(github) = created(
        workspace,
        Mutation::NewMcpServer {
            name: "github".into(),
            connects: McpConnects::Command,
            id: None,
        },
    ) else {
        panic!("a Code document")
    };
    github
}

#[test]
fn a_code_set_cannot_put_a_value_under_an_mcp_server_env() {
    let mut workspace = workspace();
    let github = mcp_server(&mut workspace);
    let tide = agent(&mut workspace, "tide", Template::CanEdit.id(), None);

    let failure = workspace
        .cli(
            tide,
            "code set",
            set(
                &github,
                "{\"command\": \"gh\", \"env\": {\"GITHUB_TOKEN\": \"ghp_s3cret\"}}",
            ),
        )
        .unwrap_err();
    assert_eq!(failure.code, "refused");
    assert!(!failure.error.contains("ghp_s3cret"));
    assert!(!workspace.code_text(&github).unwrap().contains("ghp_s3cret"));
}

#[test]
fn a_proposed_code_set_cannot_keep_a_value_under_an_mcp_server_env() {
    let mut workspace = workspace();
    let github = mcp_server(&mut workspace);
    let Created::Role(suggest) = created(
        &mut workspace,
        Mutation::CreateRole {
            setup: RoleSetup {
                name: "Suggest".into(),
                grants: vec![Grant {
                    target: Target::Workspace,
                    allows: Allows {
                        read: true,
                        propose: true,
                        apply: false,
                        approve: false,
                        manage: false,
                    },
                }],
                sensitive: Sensitive::ALL.to_vec(),
            },
        },
    ) else {
        panic!("a Role")
    };
    apply(
        &mut workspace,
        Mutation::SetAgentRole {
            agent: AgentProfileId::new("scribe"),
            role: suggest.clone(),
        },
    )
    .unwrap();
    let scribe = agent(&mut workspace, "scribe", suggest, None);

    let failure = workspace
        .cli(
            scribe,
            "code set",
            set(
                &github,
                "{\"command\": \"gh\", \"env\": {\"GITHUB_TOKEN\": \"ghp_s3cret\"}}",
            ),
        )
        .unwrap_err();
    assert_eq!(failure.code, "refused");
    assert!(workspace.proposals().unwrap().is_empty());
}
