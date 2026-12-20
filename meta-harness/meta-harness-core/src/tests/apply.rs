use std::cell::RefCell;
use std::collections::BTreeMap;

use super::capabilities::{approve, keys, ok};
use super::config::{Fixture, command_server, instruction, skill};
use crate::config::{
    ApplyReport, Block, BlockKind, BlockState, Blocks, Change, Follows, McpServer, ValueKind,
};

fn workspace(id: &str, name: &str) -> Follows {
    Follows {
        workspace: id.to_owned(),
        name: name.to_owned(),
    }
}

fn north() -> Follows {
    workspace("ws-north", "Studio North")
}

fn rules(text: &str) -> Blocks {
    Blocks {
        instructions: BTreeMap::from([("rules".to_owned(), text.to_owned())]),
        ..Blocks::default()
    }
}

fn block(kind: BlockKind, name: &str) -> Block {
    Block {
        kind,
        name: name.to_owned(),
    }
}

fn state(report: &ApplyReport, kind: BlockKind, name: &str) -> BlockState {
    report
        .blocks
        .iter()
        .find(|entry| entry.block == block(kind, name))
        .unwrap_or_else(|| panic!("{name} is not in {report:?}"))
        .state
        .clone()
}

#[test]
fn a_host_follows_the_first_workspace_that_applies_and_refuses_another() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    let home = workspace("ws-home", "Home");
    assert_eq!(store.follows().unwrap(), None);

    let failed = store
        .apply(&north(), &rules("x"), &[], |blocks, _| {
            if blocks.instructions.is_empty() {
                Ok(())
            } else {
                Err("full".to_owned())
            }
        })
        .unwrap();
    assert_eq!(
        state(&failed, BlockKind::Instruction, "rules"),
        BlockState::Failed("full".to_owned())
    );
    assert_eq!(store.follows().unwrap(), None);

    let report = store.apply(&north(), &rules("x"), &[], ok).unwrap();
    assert_eq!(
        state(&report, BlockKind::Instruction, "rules"),
        BlockState::Applied
    );
    assert_eq!(report.revision, 1);
    assert_eq!(store.follows().unwrap(), Some(north()));
    let clients: Vec<String> = store.log().unwrap().into_iter().map(|e| e.client).collect();
    assert_eq!(
        clients,
        ["Workspace Studio North", "Workspace Studio North"]
    );

    for error in [
        store.apply(&home, &rules("y"), &[], ok).unwrap_err(),
        store.compare(&home.workspace, &rules("y")).unwrap_err(),
    ] {
        assert!(error.contains("Studio North"), "{error}");
    }
    assert_eq!(store.current().unwrap().blocks, rules("x"));

    store.follow(&home).unwrap();
    assert_eq!(store.follows().unwrap(), Some(home.clone()));
    let report = store.apply(&home, &rules("x"), &[], ok).unwrap();
    assert_eq!(
        state(&report, BlockKind::Instruction, "rules"),
        BlockState::Applied
    );
}

#[test]
fn a_change_made_on_the_host_differs_until_the_workspace_takes_it_over_or_overwrites_it() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    store
        .apply(&north(), &rules("Run the tests."), &[], ok)
        .unwrap();
    approve(store, vec![instruction("rules", "Run all tests.")]);
    let host_version = BlockState::Differs(instruction("rules", "Run all tests."));

    let desired = rules("Run the tests first.");
    let compared = store.compare(&north().workspace, &desired).unwrap();
    assert_eq!(
        state(&compared, BlockKind::Instruction, "rules"),
        host_version
    );
    let report = store.apply(&north(), &desired, &[], ok).unwrap();
    assert_eq!(
        state(&report, BlockKind::Instruction, "rules"),
        host_version
    );
    assert_eq!(store.current().unwrap().blocks, rules("Run all tests."));

    let overwrite = [block(BlockKind::Instruction, "rules")];
    let report = store.apply(&north(), &desired, &overwrite, ok).unwrap();
    assert_eq!(
        state(&report, BlockKind::Instruction, "rules"),
        BlockState::Applied
    );
    assert_eq!(store.current().unwrap().blocks, desired);

    approve(store, vec![instruction("rules", "Mine.")]);
    let revision = store.current().unwrap().revision;
    let taken = store.apply(&north(), &rules("Mine."), &[], ok).unwrap();
    assert_eq!(
        state(&taken, BlockKind::Instruction, "rules"),
        BlockState::Applied
    );
    assert_eq!(taken.revision, revision);
    let next = store.apply(&north(), &rules("Next."), &[], ok).unwrap();
    assert_eq!(
        state(&next, BlockKind::Instruction, "rules"),
        BlockState::Applied
    );
    assert_eq!(store.current().unwrap().blocks, rules("Next."));

    approve(
        store,
        vec![Change::Instruction {
            name: "rules".to_owned(),
            text: None,
        }],
    );
    let removed = store.apply(&north(), &rules("Next."), &[], ok).unwrap();
    assert_eq!(
        state(&removed, BlockKind::Instruction, "rules"),
        BlockState::Differs(Change::Instruction {
            name: "rules".to_owned(),
            text: None
        })
    );
}

#[test]
fn only_different_mcp_keys_differ_and_a_compare_writes_nothing() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    let docs = |env: &[&str]| Blocks {
        mcp_servers: BTreeMap::from([(
            "docs".to_owned(),
            McpServer::Command {
                command: "docs-mcp".to_owned(),
                args: vec!["--stdio".to_owned()],
                env: keys(env),
            },
        )]),
        ..Blocks::default()
    };
    store.apply(&north(), &docs(&["TOKEN"]), &[], ok).unwrap();
    store
        .set_value("docs", ValueKind::Env, "TOKEN", "this host's", ok)
        .unwrap();
    let report = store.apply(&north(), &docs(&["TOKEN"]), &[], ok).unwrap();
    assert_eq!(
        state(&report, BlockKind::McpServer, "docs"),
        BlockState::Applied
    );
    assert_eq!(report.values["docs"].env, keys(&["TOKEN"]));

    let mut more = docs(&["TOKEN"]);
    more.instructions.insert("rules".to_owned(), "x".to_owned());
    let revision = store.current().unwrap().revision;
    let compared = store.compare(&north().workspace, &more).unwrap();
    assert_eq!(
        state(&compared, BlockKind::Instruction, "rules"),
        BlockState::Pending
    );
    assert_eq!(
        state(&compared, BlockKind::McpServer, "docs"),
        BlockState::Applied
    );
    assert_eq!(store.current().unwrap().revision, revision);

    approve(
        store,
        vec![command_server("docs", "docs-mcp", &["TOKEN", "OTHER"])],
    );
    let report = store.apply(&north(), &docs(&["TOKEN"]), &[], ok).unwrap();
    assert_eq!(
        state(&report, BlockKind::McpServer, "docs"),
        BlockState::Differs(command_server("docs", "docs-mcp", &["TOKEN", "OTHER"]))
    );
    assert_eq!(
        store.values().unwrap().get("docs", ValueKind::Env, "TOKEN"),
        Some("this host's")
    );
}

#[test]
fn an_mcp_value_is_dropped_when_the_workspace_changes_its_servers_target() {
    let url = |url: &str| McpServer::Url {
        url: url.to_owned(),
        headers: keys(&["Authorization"]),
    };
    let command = |command: &str, args: &[&str]| McpServer::Command {
        command: command.to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        env: keys(&["TOKEN"]),
    };
    let github = |server: McpServer, text: &str| {
        let mut blocks = rules(text);
        blocks.mcp_servers.insert("github".to_owned(), server);
        blocks
    };
    let header = (ValueKind::Header, "Authorization");
    let env = (ValueKind::Env, "TOKEN");
    let stdio = command("gh", &["--stdio"]);
    for ((kind, key), before, after, kept) in [
        (header, url("https://a"), url("https://a"), true),
        (header, url("https://a"), url("https://b"), false),
        (env, stdio.clone(), stdio.clone(), true),
        (env, stdio.clone(), command("other", &["--stdio"]), false),
        (env, stdio.clone(), command("gh", &["--proxy"]), false),
    ] {
        let fixture = Fixture::new();
        let store = &fixture.store;
        store
            .apply(&north(), &github(before, "x"), &[], ok)
            .unwrap();
        store
            .set_value("github", kind, key, "the owner's", ok)
            .unwrap();
        let rendered = RefCell::new(None);
        let report = store
            .apply(&north(), &github(after.clone(), "y"), &[], |_, values| {
                rendered.replace(values.get("github", kind, key).map(str::to_owned));
                Ok(())
            })
            .unwrap();
        let expected = kept.then_some("the owner's");
        assert_eq!(rendered.into_inner().as_deref(), expected, "{after:?}");
        let reported = report
            .values
            .get("github")
            .is_some_and(|keys| keys.env.contains(key) || keys.headers.contains(key));
        assert_eq!(reported, kept, "{after:?}");
        assert_eq!(
            store.values().unwrap().get("github", kind, key),
            expected,
            "{after:?}"
        );
    }
}

#[test]
fn a_failed_write_leaves_the_host_as_it_was_and_overwriting_a_host_only_item_removes_it() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    store.apply(&north(), &rules("x"), &[], ok).unwrap();
    approve(store, vec![skill("local")]);
    let before = store.current().unwrap();
    let entries = store.log().unwrap().len();

    let mut desired = rules("y");
    desired
        .instructions
        .insert("notes".to_owned(), "z".to_owned());
    let written = RefCell::new(Vec::new());
    let report = store
        .apply(&north(), &desired, &[], |blocks, _| {
            written.borrow_mut().push(blocks.clone());
            if blocks.instructions.contains_key("notes") {
                Err("The disk is full.".to_owned())
            } else {
                Ok(())
            }
        })
        .unwrap();
    let full = BlockState::Failed("The disk is full.".to_owned());
    assert_eq!(state(&report, BlockKind::Instruction, "rules"), full);
    assert_eq!(state(&report, BlockKind::Instruction, "notes"), full);
    assert_eq!(
        state(&report, BlockKind::Skill, "local"),
        BlockState::Differs(skill("local"))
    );
    assert_eq!(written.into_inner().last(), Some(&before.blocks));
    assert_eq!(store.current().unwrap(), before);
    assert_eq!(store.log().unwrap().len(), entries);

    let overwrite = [block(BlockKind::Skill, "local")];
    let report = store.apply(&north(), &desired, &overwrite, ok).unwrap();
    assert_eq!(
        state(&report, BlockKind::Instruction, "rules"),
        BlockState::Applied
    );
    assert_eq!(
        state(&report, BlockKind::Skill, "local"),
        BlockState::Applied
    );
    assert_eq!(store.current().unwrap().blocks, desired);
}

#[test]
fn an_unchanged_apply_writes_unreconciled_homes_and_reports_their_failure() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    store.apply(&north(), &rules("x"), &[], ok).unwrap();
    store.set_reconciled(false);

    let failed = store
        .apply(&north(), &rules("x"), &[], |_, _| Err("full".to_owned()))
        .unwrap_err();
    assert_eq!(failed, "full");
    assert!(!store.reconciled());

    let written = RefCell::new(Vec::new());
    let report = store
        .apply(&north(), &rules("x"), &[], |blocks, _| {
            written.borrow_mut().push(blocks.clone());
            Ok(())
        })
        .unwrap();
    assert_eq!(
        state(&report, BlockKind::Instruction, "rules"),
        BlockState::Applied
    );
    assert_eq!(written.into_inner(), vec![rules("x")]);
    assert!(store.reconciled());
}
