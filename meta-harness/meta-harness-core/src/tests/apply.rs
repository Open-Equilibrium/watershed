use std::cell::RefCell;
use std::collections::BTreeMap;

use super::capabilities::{approve, keys, ok};
use super::config::{Fixture, skill};
use crate::config::{
    ApplyReport, Block, BlockKind, BlockState, Blocks, Follows, McpServer, ValueKind,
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
    let full = |blocks: &Blocks, _: &_| match blocks.instructions.is_empty() {
        true => Ok(()),
        false => Err("full".to_owned()),
    };
    let failed = store.apply(&north(), &rules("x"), &[], full).unwrap();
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
    assert_eq!(store.follows().unwrap(), Some(north()));
    for error in [
        store.apply(&home, &rules("y"), &[], ok).unwrap_err(),
        store.compare(&home.workspace, &rules("y")).unwrap_err(),
    ] {
        assert!(error.contains("Studio North"), "{error}");
    }
    store.set_reconciled(false);
    let failed = store.apply(&north(), &rules("x"), &[], |_, _| Err("full".to_owned()));
    assert_eq!(failed.unwrap_err(), "full");
    assert!(!store.reconciled());
    let written = RefCell::new(Vec::new());
    store
        .apply(&north(), &rules("x"), &[], |blocks, _| {
            written.borrow_mut().push(blocks.clone());
            Ok(())
        })
        .unwrap();
    assert_eq!(written.into_inner(), vec![rules("x")]);
    assert!(store.reconciled());

    approve(store, vec![skill("local")]);
    let report = store.apply(&north(), &rules("y"), &[], ok).unwrap();
    assert_eq!(
        state(&report, BlockKind::Skill, "local"),
        BlockState::Differs(skill("local"))
    );
    let overwrite = [Block {
        kind: BlockKind::Skill,
        name: "local".to_owned(),
    }];
    store.apply(&north(), &rules("y"), &overwrite, ok).unwrap();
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
            .apply(&north(), &github(before, "x"), &[], ok)
            .unwrap();
        store
            .set_value("github", kind, key, "the owner's", ok)
            .unwrap();
        let rendered = RefCell::new(None);
        store
            .apply(&north(), &github(after.clone(), "y"), &[], |_, values| {
                rendered.replace(values.get("github", kind, key).map(str::to_owned));
                Ok(())
            })
            .unwrap();
        let expected = kept.then_some("the owner's");
        assert_eq!(rendered.into_inner().as_deref(), expected, "{after:?}");
        assert_eq!(store.values().unwrap().get("github", kind, key), expected);
    }
}
