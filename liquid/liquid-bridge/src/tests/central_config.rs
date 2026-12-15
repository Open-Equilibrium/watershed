use std::collections::BTreeMap;

use meta_harness_core::{Change, McpServer};
use serde_json::json;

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
    assert!(propose_instruction_with(&host, "news-bot", "Read the feeds.", None).unwrap());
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
    assert!(propose_skill_with(&host, "liquid-apps", "edited", Some("")).is_err());
    assert_eq!(
        run(host.host.config()).unwrap().blocks.skills["liquid-apps"],
        liquid_before
    );
    assert!(
        propose_skill_with(
            &host,
            "weekly-review",
            "Summarize the week again.",
            Some("Summarize the week."),
        )
        .unwrap()
    );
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

#[test]
fn a_save_is_refused_when_its_text_changed_since_it_was_loaded() {
    let home = Home::new("stale-save");
    let (service, host) = start(&home.0);
    let seeded = vec![
        Change::Instruction {
            name: "news-bot".to_owned(),
            text: Some("Read the feeds.".to_owned()),
        },
        Change::Skill {
            name: "weekly-review".to_owned(),
            files: Some(BTreeMap::from([(
                "SKILL.md".to_owned(),
                "Summarize the week.".to_owned(),
            )])),
        },
    ];
    let number = run(host.host.propose("Seed config", seeded)).unwrap();
    run(host.host.approve(number)).unwrap();
    assert!(
        propose_instruction_with(
            &host,
            "news-bot",
            "Read the feeds hourly.",
            Some("Read the feeds.")
        )
        .unwrap()
    );
    assert!(
        propose_skill_with(
            &host,
            "weekly-review",
            "Summarize the week hourly.",
            Some("Summarize the week."),
        )
        .unwrap()
    );
    assert!(
        !propose_instruction_with(
            &host,
            "news-bot",
            "Read the feeds twice.",
            Some("Read the feeds.")
        )
        .unwrap()
    );
    assert!(
        !propose_skill_with(
            &host,
            "weekly-review",
            "Summarize the week twice.",
            Some("Summarize the week."),
        )
        .unwrap()
    );
    let config = run(host.host.config()).unwrap().blocks;
    assert_eq!(config.instructions["news-bot"], "Read the feeds hourly.");
    assert_eq!(
        config.skills["weekly-review"]["SKILL.md"],
        "Summarize the week hourly."
    );
    assert!(run(host.host.pending()).unwrap().is_empty());
    RUNTIME.block_on(service.stop());
}

#[test]
fn a_save_is_refused_when_the_block_it_was_loaded_from_was_deleted_even_if_it_was_empty() {
    let home = Home::new("deleted-block");
    let (service, host) = start(&home.0);
    let seeded = vec![
        Change::Instruction {
            name: "empty-bot".to_owned(),
            text: Some(String::new()),
        },
        Change::Skill {
            name: "empty-skill".to_owned(),
            files: Some(BTreeMap::from([("SKILL.md".to_owned(), String::new())])),
        },
    ];
    let number = run(host.host.propose("Seed config", seeded)).unwrap();
    run(host.host.approve(number)).unwrap();
    let deleted = vec![
        Change::Instruction {
            name: "empty-bot".to_owned(),
            text: None,
        },
        Change::Skill {
            name: "empty-skill".to_owned(),
            files: None,
        },
    ];
    let number = run(host.host.propose("Delete config", deleted)).unwrap();
    run(host.host.approve(number)).unwrap();
    assert!(!propose_instruction_with(&host, "empty-bot", "Read the feeds.", Some("")).unwrap());
    assert!(!propose_skill_with(&host, "empty-skill", "Summarize the week.", Some("")).unwrap());
    let config = run(host.host.config()).unwrap().blocks;
    assert!(!config.instructions.contains_key("empty-bot"));
    assert!(!config.skills.contains_key("empty-skill"));
    assert!(run(host.host.pending()).unwrap().is_empty());
    RUNTIME.block_on(service.stop());
}

#[test]
fn a_save_refused_for_its_size_leaves_no_pending_proposal_and_a_retry_adds_none() {
    let home = Home::new("refused-size");
    let (service, host) = start(&home.0);
    let filler = (0..31)
        .map(|n| Change::Instruction {
            name: format!("filler-{n:02}"),
            text: Some("a".repeat(256 * 1024)),
        })
        .collect();
    let number = run(host.host.propose("Fill the config", filler)).unwrap();
    run(host.host.approve(number)).unwrap();
    let text = "b".repeat(256 * 1024);
    assert!(propose_instruction_with(&host, "too-big", &text, None).is_err());
    assert!(run(host.host.pending()).unwrap().is_empty());
    assert!(propose_instruction_with(&host, "too-big", &text, None).is_err());
    assert!(run(host.host.pending()).unwrap().is_empty());
    RUNTIME.block_on(service.stop());
}

#[test]
fn mcp_servers_reach_the_app_as_a_summary_without_values() {
    let home = Home::new("mcp-redacted");
    let (service, host) = start(&home.0);
    let servers = vec![
        Change::McpServer {
            name: "docs".to_owned(),
            server: Some(McpServer::Command {
                command: "/opt/tools/docs-mcp".to_owned(),
                args: vec![
                    "--api-key".to_owned(),
                    "sk-live-123".to_owned(),
                    "--port=8080".to_owned(),
                    "ops-team".to_owned(),
                ],
                env: BTreeMap::from([("GITHUB_TOKEN".to_owned(), "ghp-secret".to_owned())]),
            }),
        },
        Change::McpServer {
            name: "remote".to_owned(),
            server: Some(McpServer::Url {
                url: "https://user:pass@example.com:8443/mcp/tok_abc123?token=abc#frag".to_owned(),
            }),
        },
    ];
    let number = run(host.host.propose("Add MCP servers", servers)).unwrap();
    run(host.host.approve(number)).unwrap();
    let config = central_config_with(&host).unwrap();
    let shown = |name: &str| {
        let item = config
            .mcp_servers
            .iter()
            .find(|item| item.name == name)
            .unwrap();
        serde_json::from_str::<serde_json::Value>(&item.text).unwrap()
    };
    assert_eq!(
        shown("docs"),
        json!({"command": {
            "command": "docs-mcp",
            "args": ["••••", "••••", "••••", "••••"],
            "env": {"GITHUB_TOKEN": "••••"}
        }})
    );
    assert_eq!(
        shown("remote"),
        json!({"url": {"url": "https://example.com:8443"}})
    );
    RUNTIME.block_on(service.stop());
}

#[test]
fn an_mcp_address_shows_neither_a_backslash_path_nor_an_address_that_does_not_parse() {
    let home = Home::new("mcp-address");
    let (service, host) = start(&home.0);
    let servers = vec![
        Change::McpServer {
            name: "backslash".to_owned(),
            server: Some(McpServer::Url {
                url: "https://example.com\\tok_abc123".to_owned(),
            }),
        },
        Change::McpServer {
            name: "no-host".to_owned(),
            server: Some(McpServer::Url {
                url: "https:///tok_abc123".to_owned(),
            }),
        },
    ];
    let number = run(host.host.propose("Add MCP servers", servers)).unwrap();
    run(host.host.approve(number)).unwrap();
    let config = central_config_with(&host).unwrap();
    let shown = |name: &str| {
        let item = config
            .mcp_servers
            .iter()
            .find(|item| item.name == name)
            .unwrap();
        serde_json::from_str::<serde_json::Value>(&item.text).unwrap()
    };
    assert_eq!(
        shown("backslash"),
        json!({"url": {"url": "https://example.com"}})
    );
    assert_eq!(shown("no-host"), json!({"url": {"url": "••••"}}));
    RUNTIME.block_on(service.stop());
}
