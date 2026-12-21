use std::cell::RefCell;
use std::collections::BTreeMap;

use super::capabilities::{approve, keys, ok};
use super::config::{Fixture, skill};
use crate::config::{
    ApplyReport, Block, BlockKind, BlockState, Blocks, CapabilitySet, Follows, McpServer, Sets,
    ValueKind,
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

fn state(report: &ApplyReport, kind: BlockKind, name: &str) -> BlockState {
    let block = Block {
        kind,
        name: name.to_owned(),
    };
    let entry = report.blocks.iter().find(|entry| entry.block == block);
    entry
        .unwrap_or_else(|| panic!("{name} is not in {report:?}"))
        .state
        .clone()
}

#[test]
fn a_host_follows_one_workspace_and_a_failed_write_leaves_it_as_it_was() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    let home = workspace("ws-home", "Home");
    let full = |blocks: &Blocks| match blocks.instructions.is_empty() {
        true => Ok(()),
        false => Err("full".to_owned()),
    };
    let failed = store.apply(&north(), &rules("x"), None, &[], full).unwrap();
    assert_eq!(
        state(&failed, BlockKind::Instruction, "rules"),
        BlockState::Failed("full".to_owned())
    );
    assert_eq!(store.follows().unwrap(), None);

    let report = store.apply(&north(), &rules("x"), None, &[], ok).unwrap();
    assert_eq!(
        state(&report, BlockKind::Instruction, "rules"),
        BlockState::Applied
    );
    assert_eq!(store.follows().unwrap(), Some(north()));
    for error in [
        store.apply(&home, &rules("y"), None, &[], ok).unwrap_err(),
        store.compare(&home.workspace, &rules("y")).unwrap_err(),
    ] {
        assert!(error.contains("Studio North"), "{error}");
    }
    store.set_reconciled(false);
    let failed = store.apply(&north(), &rules("x"), None, &[], |_| Err("full".to_owned()));
    assert_eq!(failed.unwrap_err(), "full");
    assert!(!store.reconciled());
    let written = RefCell::new(Vec::new());
    store
        .apply(&north(), &rules("x"), None, &[], |blocks| {
            written.borrow_mut().push(blocks.clone());
            Ok(())
        })
        .unwrap();
    assert_eq!(written.into_inner(), vec![rules("x")]);
    assert!(store.reconciled());

    approve(store, vec![skill("local")]);
    let report = store.apply(&north(), &rules("y"), None, &[], ok).unwrap();
    assert_eq!(
        state(&report, BlockKind::Skill, "local"),
        BlockState::Differs(skill("local"))
    );
    let overwrite = [Block {
        kind: BlockKind::Skill,
        name: "local".to_owned(),
    }];
    store
        .apply(&north(), &rules("y"), None, &overwrite, ok)
        .unwrap();
    assert_eq!(store.current().unwrap().blocks, rules("y"));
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
        (env, stdio.clone(), command("other", &["--stdio"]), false),
        (env, stdio.clone(), command("gh", &["--proxy"]), false),
    ] {
        let fixture = Fixture::new();
        let store = &fixture.store;
        store
            .apply(&north(), &github(before, "x"), None, &[], ok)
            .unwrap();
        store.set_value("github", kind, key, "the owner's").unwrap();
        store
            .apply(&north(), &github(after.clone(), "y"), None, &[], ok)
            .unwrap();
        let expected = kept.then_some("the owner's");
        let values = store.catalog().unwrap().values;
        assert_eq!(values.get("github", kind, key), expected, "{after:?}");
    }
}

fn set(id: &str, name: &str, skills: &[&str], servers: &[&str]) -> CapabilitySet {
    CapabilitySet {
        id: id.to_owned(),
        name: name.to_owned(),
        skills: keys(skills),
        servers: keys(servers),
    }
}

fn sets(default: Option<&str>, sets: Vec<CapabilitySet>) -> Sets {
    Sets {
        default: default.map(str::to_owned),
        sets,
        ..Sets::default()
    }
}

#[test]
fn a_host_takes_the_workspaces_sets_with_an_apply_and_keeps_them_until_the_next_ones() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    let take = |blocks: &Blocks, sets: Option<&Sets>| store.apply(&north(), blocks, sets, &[], ok);
    take(&rules("x"), None).unwrap();
    assert_eq!(store.current().unwrap().sets, None);

    let hiring = sets(
        Some("s2"),
        vec![
            set("s2", "Hiring", &["screen"], &["docs", "gone"]),
            set("s1", "Everyday", &[], &[]),
        ],
    );
    let refused = store.apply(&north(), &rules("y"), Some(&hiring), &[], |blocks| {
        if *blocks == rules("y") {
            Err("full".to_owned())
        } else {
            Ok(())
        }
    });
    assert_eq!(
        state(&refused.unwrap(), BlockKind::Instruction, "rules"),
        BlockState::Failed("full".to_owned())
    );
    assert_eq!(store.current().unwrap().sets, None);

    let revision = store.current().unwrap().revision;
    take(&rules("x"), Some(&hiring)).unwrap();
    let current = fixture.reopen().current().unwrap();
    assert_eq!(
        (current.revision, current.sets),
        (revision, Some(hiring.clone()))
    );
    take(&rules("y"), None).unwrap();
    assert_eq!(store.current().unwrap().sets, Some(hiring));
    let none = sets(None, Vec::new());
    take(&rules("y"), Some(&none)).unwrap();
    assert_eq!(store.current().unwrap().sets, Some(none));
}

#[test]
fn sets_a_host_cannot_hold_are_refused_with_their_reason() {
    let fixture = Fixture::new();
    let many = |count: usize| -> Vec<CapabilitySet> {
        (0..count)
            .map(|n| set(&format!("s{n}"), &format!("Set {n}"), &[], &[]))
            .collect()
    };
    let entries: Vec<String> = (0..257).map(|n| format!("e{n}")).collect();
    let entries: Vec<&str> = entries.iter().map(String::as_str).collect();
    for (wanted, reason) in [
        (sets(None, many(65)), "64 capability sets"),
        (sets(None, vec![set("s", "Hiring", &entries, &[])]), "256"),
        (sets(None, vec![set("s", "Hiring", &[], &entries)]), "256"),
        (sets(None, vec![set("", "Hiring", &[], &[])]), "id"),
        (sets(None, vec![set("s", " ", &[], &[])]), "name"),
        (
            sets(None, vec![set("s", &"n".repeat(65), &[], &[])]),
            "name",
        ),
        (
            sets(None, vec![set("s", "Hir\u{202E}ing", &[], &[])]),
            "name",
        ),
        (sets(None, vec![set("s", "Hiring", &["../x"], &[])]), "name"),
        (
            sets(
                None,
                vec![set("a", "Hiring", &[], &[]), set("b", "hiring", &[], &[])],
            ),
            "share",
        ),
        (
            sets(
                None,
                vec![set("a", "One", &[], &[]), set("a", "Two", &[], &[])],
            ),
            "share",
        ),
        (sets(Some("gone"), many(1)), "default"),
    ] {
        let error = fixture
            .store
            .apply(&north(), &rules("x"), Some(&wanted), &[], ok)
            .unwrap_err();
        assert!(error.contains(reason), "{error} lacks {reason}");
    }
    assert_eq!(fixture.store.follows().unwrap(), None);
    fixture
        .store
        .apply(&north(), &rules("x"), Some(&sets(None, many(64))), &[], ok)
        .unwrap();
}
