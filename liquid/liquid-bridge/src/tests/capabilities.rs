use meta_harness_core::{Change, McpServer, ValueKind};

use crate::api::capabilities::{
    BridgeBlockReport, BridgeBlockState, BridgeCapabilities, BridgeCapabilityText, BridgeFollows,
    BridgeSkill,
};
use crate::api::handoff::{BridgeConfigKind, BridgeDirection};
use crate::api::session::{AgentHost, run};

use super::t3::{Home, start, stop};

pub(super) fn text(name: &str, text: &str) -> BridgeCapabilityText {
    BridgeCapabilityText {
        name: name.to_owned(),
        text: text.to_owned(),
    }
}

fn north() -> BridgeFollows {
    BridgeFollows {
        workspace: "ws-north".to_owned(),
        name: "Studio North".to_owned(),
    }
}

fn desired(rules: &str) -> BridgeCapabilities {
    BridgeCapabilities {
        instructions: vec![text("rules", rules)],
        skills: vec![BridgeSkill {
            name: "review".to_owned(),
            files: vec![text("SKILL.md", "---\nname: review\n---\n")],
        }],
        mcp_servers: vec![text(
            "github",
            "{\"command\": \"gh-mcp\", \"args\": [], \"env\": {\"GITHUB_TOKEN\": null}}",
        )],
        sets: None,
        sent: None,
    }
}

fn edit(host: &AgentHost, name: &str, written: &str) {
    let edited = Change::Instruction {
        name: name.to_owned(),
        text: Some(written.to_owned()),
    };
    change(host, edited);
}

fn change(host: &AgentHost, edited: Change) {
    let number = run(host.host.propose("Edited on the host", vec![edited])).unwrap();
    run(host.host.approve(number)).unwrap();
}

#[test]
fn a_configuration_is_brought_to_another_host_only_as_it_was_shown() {
    let homes = [Home::new("bring-from"), Home::new("bring-to")];
    let (first, from) = start(&homes[0].0);
    let (second, to) = start(&homes[1].0);
    from.capabilities_apply(north(), desired("Run the tests."), Vec::new(), Vec::new())
        .unwrap();
    edit(&to, "rules", "Rest.");
    edit(&to, "tone", "Be kind.");
    let held = |host: &AgentHost| run(host.host.config()).unwrap().blocks;
    let before = held(&to);
    let shown = to.configuration_changes(&from).unwrap();
    let changes = shown.changes().into_iter();
    let changes: Vec<_> = changes
        .map(|change| (change.kind, change.name, change.direction))
        .collect();
    let change = |kind, name: &str, direction| (kind, name.to_owned(), direction);
    assert_eq!(
        changes,
        [
            change(
                BridgeConfigKind::Instruction,
                "rules",
                BridgeDirection::Replace
            ),
            change(
                BridgeConfigKind::Instruction,
                "tone",
                BridgeDirection::Remove
            ),
            change(BridgeConfigKind::Skill, "review", BridgeDirection::Add),
            change(BridgeConfigKind::McpServer, "github", BridgeDirection::Add),
        ]
    );
    edit(&from, "rules", "Run all tests.");
    let refused = to.bring_configuration(&from, &shown).unwrap_err();
    assert!(
        refused.starts_with("The configuration changed after its changes were shown"),
        "{refused}"
    );
    assert_eq!(held(&to), before, "nothing is written");
    let shown = to.configuration_changes(&from).unwrap();
    to.bring_configuration(&from, &shown).unwrap();
    assert_eq!(held(&to), held(&from));
    stop(first);
    stop(second);
}

#[test]
fn a_workspace_applies_its_capabilities_and_sees_what_changed_on_the_host() {
    let home = Home::new("capabilities");
    let (service, host) = start(&home.0);
    assert_eq!(host.capabilities_follows().unwrap(), None);

    let report = host
        .capabilities_apply(north(), desired("Run the tests."), Vec::new(), Vec::new())
        .unwrap();
    assert!(
        report
            .blocks
            .iter()
            .all(|block| block.state == BridgeBlockState::Applied),
        "{report:?}"
    );
    assert_eq!(report.blocks.len(), 3);
    assert_eq!(host.capabilities_follows().unwrap(), Some(north()));
    let current = run(host.host.config()).unwrap().blocks;
    assert!(current.mcp_servers.contains_key("github"));

    edit(&host, "rules", "Run all tests.");
    let current = host.capabilities_current().unwrap();
    assert_eq!(current.instructions, vec![text("rules", "Run all tests.")]);
    assert_eq!(current.skills, desired("x").skills);
    assert_eq!(current.mcp_servers[0].name, "github");
    let mut reapplied = desired("Run all tests.");
    reapplied.mcp_servers = current.mcp_servers;
    assert!(
        host.capabilities_compare("ws-north".to_owned(), reapplied)
            .unwrap()
            .blocks
            .iter()
            .all(|block| block.state == BridgeBlockState::Applied)
    );
    let compared = host
        .capabilities_compare("ws-north".to_owned(), desired("Run the tests first."))
        .unwrap();
    let rules = compared
        .blocks
        .iter()
        .find(|block| block.name == "rules")
        .unwrap();
    assert_eq!(rules.state, BridgeBlockState::Differs);
    assert_eq!(rules.host_text.as_deref(), Some("Run all tests."));
    let newer = |rules: &str| {
        let wanted = desired(rules);
        let report = host.capabilities_compare("ws-north".to_owned(), wanted);
        report.unwrap().newer.len()
    };
    assert_eq!(
        (newer("Run the tests."), newer("Run the tests first.")),
        (0, 1)
    );

    let replace = |seen: &BridgeBlockReport| {
        let wanted = desired("Run the tests first.");
        host.capabilities_apply(north(), wanted, vec![seen.clone()], Vec::new())
    };
    edit(&host, "rules", "Run no tests.");
    assert!(replace(rules).unwrap_err().contains("since it was shown"));
    assert_eq!(
        run(host.host.config()).unwrap().blocks.instructions["rules"],
        "Run no tests."
    );
    edit(&host, "rules", "Run all tests.");
    replace(rules).unwrap();
    assert_eq!(
        run(host.host.config()).unwrap().blocks.instructions["rules"],
        "Run the tests first."
    );

    let server = McpServer::Command {
        command: "gh-mcp".to_owned(),
        args: vec!["--all".to_owned()],
        env: ["GITHUB_TOKEN".to_owned()].into(),
    };
    let edited = Change::McpServer {
        name: "github".to_owned(),
        server: Some(server),
    };
    change(&host, edited);
    let wanted = || desired("Run the tests first.");
    let github = || {
        let report = host.capabilities_compare("ws-north".to_owned(), wanted());
        let mut blocks = report.unwrap().blocks.into_iter();
        blocks.find(|block| block.name == "github").unwrap()
    };
    let replace = |seen: BridgeBlockReport| {
        host.capabilities_apply(north(), wanted(), vec![seen], Vec::new())
    };
    let before = github();
    assert_eq!(before.deletes.as_ref().unwrap().env.len(), 0);
    let value = "ghp-456".to_owned().into();
    run(host
        .host
        .set_value("github", ValueKind::Env, "GITHUB_TOKEN", value))
    .unwrap();
    let after = github();
    assert_eq!(after.deletes.as_ref().unwrap().env, ["GITHUB_TOKEN"]);
    assert!(!format!("{after:?}").contains("ghp-456"));
    assert!(replace(before).unwrap_err().contains("since it was shown"));
    assert!(replace(after).unwrap().values.is_empty());

    let mut leaked = desired("x");
    leaked.mcp_servers = vec![text(
        "github",
        "{\"command\": \"gh-mcp\", \"env\": {\"GITHUB_TOKEN\": \"ghp-123\"}}",
    )];
    let servers = run(host.host.config()).unwrap().blocks.mcp_servers;
    for report in [
        host.capabilities_compare("ws-north".to_owned(), leaked.clone())
            .unwrap(),
        host.capabilities_apply(north(), leaked, Vec::new(), Vec::new())
            .unwrap(),
    ] {
        let github = report
            .blocks
            .iter()
            .find(|block| block.name == "github")
            .unwrap();
        assert_eq!(github.state, BridgeBlockState::Failed);
        let error = github.error.as_deref().unwrap();
        assert!(
            error.contains("a person sets it there with meta config mcp set-env")
                && !error.contains("ghp-123"),
            "{error}"
        );
        assert!(
            report
                .blocks
                .iter()
                .filter(|block| block.name != "github")
                .all(|block| block.state != BridgeBlockState::Failed),
            "{report:?}"
        );
    }
    let blocks = run(host.host.config()).unwrap().blocks;
    assert_eq!(blocks.mcp_servers, servers);
    assert_eq!(blocks.instructions["rules"], "x");

    let other = BridgeFollows {
        workspace: "ws-home".to_owned(),
        name: "Home".to_owned(),
    };
    assert!(
        host.capabilities_apply(other.clone(), desired("x"), Vec::new(), Vec::new())
            .unwrap_err()
            .contains("Studio North")
    );
    host.capabilities_follow(other.clone()).unwrap();
    assert_eq!(host.capabilities_follows().unwrap(), Some(other));

    let check = host
        .capabilities_check("check.json".to_owned(), "{\"a\": }".to_owned(), false)
        .unwrap();
    assert!(check.checked && check.reason.is_none());
    assert_eq!(check.diagnostics[0].line, 1);
    let check = host
        .capabilities_check("notes.txt".to_owned(), "x".to_owned(), false)
        .unwrap();
    assert!(!check.checked && check.reason.is_some());
    stop(service);
}
