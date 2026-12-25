use std::cell::RefCell;
use std::collections::BTreeMap;

use super::capabilities::{approve, keys, ok};
use super::config::{Fixture, skill};
use crate::ToolChoice;
use crate::config::{
    ApplyReport, Block, BlockKind, BlockState, Blocks, CapabilitySet, Catalog, Change, Follows,
    McpServer, Sent, SentBlock, Sets, TakenBlock, ValueKind,
};
use crate::store::Store;

impl Store {
    pub(super) fn apply(
        &self,
        workspace: &Follows,
        wanted: &Blocks,
        sets: Option<&Sets>,
        choices: [&[Block]; 2],
        write: impl Fn(&Blocks) -> Result<(), String>,
    ) -> Result<ApplyReport, String> {
        let kept = |catalog: &Catalog| catalog.managed.clone();
        self.apply_placed(workspace, wanted, sets, choices, write, kept)
    }
}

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
    let failed = store
        .apply(&north(), &rules("x"), None, [&[], &[]], full)
        .unwrap();
    assert_eq!(
        state(&failed, BlockKind::Instruction, "rules"),
        BlockState::Failed("full".to_owned())
    );
    assert_eq!(store.follows().unwrap(), None);

    let report = store
        .apply(&north(), &rules("x"), None, [&[], &[]], ok)
        .unwrap();
    assert_eq!(
        state(&report, BlockKind::Instruction, "rules"),
        BlockState::Applied
    );
    assert_eq!(store.follows().unwrap(), Some(north()));
    for error in [
        store
            .apply(&home, &rules("y"), None, [&[], &[]], ok)
            .unwrap_err(),
        store.compare(&home.workspace, &rules("y")).unwrap_err(),
    ] {
        assert!(error.contains("Studio North"), "{error}");
    }
    store.set_reconciled(false);
    let failed = store.apply(&north(), &rules("x"), None, [&[], &[]], |_| {
        Err("full".to_owned())
    });
    assert_eq!(failed.unwrap_err(), "full");
    assert!(!store.reconciled());
    let written = RefCell::new(Vec::new());
    store
        .apply(&north(), &rules("x"), None, [&[], &[]], |blocks| {
            written.borrow_mut().push(blocks.clone());
            Ok(())
        })
        .unwrap();
    assert_eq!(written.into_inner(), vec![rules("x")]);
    assert!(store.reconciled());

    approve(store, vec![skill("local")]);
    let report = store
        .apply(&north(), &rules("y"), None, [&[], &[]], ok)
        .unwrap();
    assert_eq!(
        state(&report, BlockKind::Skill, "local"),
        BlockState::Differs(skill("local"))
    );
    let overwrite = [Block {
        kind: BlockKind::Skill,
        name: "local".to_owned(),
    }];
    store
        .apply(&north(), &rules("y"), None, [&overwrite, &[]], ok)
        .unwrap();
    assert_eq!(store.current().unwrap().blocks, rules("y"));
}

#[test]
fn a_block_left_alone_is_neither_removed_nor_taken_as_the_workspaces() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    let rule = [Block {
        kind: BlockKind::Instruction,
        name: "rules".to_owned(),
    }];
    let record = Sets {
        sent: Some(Sent {
            workspace: north().workspace,
            blocks: vec![SentBlock {
                block: rule[0].clone(),
                id: Some("p1".to_owned()),
            }],
            own: vec!["p1".to_owned(), "p2".to_owned()],
            taken: Vec::new(),
        }),
        sets: vec![CapabilitySet {
            tools: [("docs".to_owned(), ToolChoice::ReadOnly)].into(),
            ..set("hiring", "Hiring", &[], &["docs"])
        }],
        ..Sets::default()
    };
    let take = |blocks: &Blocks, leave: &[Block]| {
        let report = store.apply(&north(), blocks, Some(&record), [&[], leave], ok);
        let held = store.current().unwrap().sets.unwrap();
        assert_eq!(held.sets, record.sets);
        let sent = held.sent.unwrap();
        let taken = (sent.blocks.len(), sent.own.len());
        (
            state(&report.unwrap(), BlockKind::Instruction, "rules"),
            taken,
        )
    };
    let text = |text: &str| Change::Instruction {
        name: "rules".to_owned(),
        text: Some(text.to_owned()),
    };
    let differs = BlockState::Differs(text("x"));
    let none = Blocks::default();
    approve(store, vec![text("x")]);
    assert_eq!(take(&rules("y"), &[]), (differs.clone(), (0, 1)));
    assert_eq!(take(&rules("x"), &[]), (BlockState::Applied, (1, 2)));
    assert_eq!(take(&none, &rule), (differs.clone(), (0, 2)));
    assert_eq!(take(&none, &[]), (differs.clone(), (0, 2)));
    assert_eq!(take(&rules("y"), &[]), (differs.clone(), (0, 2)));
    assert_eq!(take(&rules("x"), &[]), (BlockState::Applied, (1, 2)));
    assert_eq!(take(&rules("y"), &rule), (differs, (0, 2)));
    assert_eq!(store.current().unwrap().blocks, rules("x"));
}

#[test]
fn a_host_records_only_take_overs_of_what_it_had_or_lacked_by_itself() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    let rule = Block {
        kind: BlockKind::Instruction,
        name: "rules".to_owned(),
    };
    let apply = |blocks: &Blocks, take_overs: &[&str], leave: &[Block]| {
        let taken = take_overs.iter().map(|take_over| TakenBlock {
            take_over: (*take_over).to_owned(),
            block: rule.clone(),
        });
        let sent = Sent {
            workspace: north().workspace,
            blocks: Vec::new(),
            own: Vec::new(),
            taken: taken.collect(),
        };
        let sets = Sets {
            sent: Some(sent),
            ..Sets::default()
        };
        let report = store.apply(&north(), blocks, Some(&sets), [&[], leave], ok);
        let taken = store.current().unwrap().sets.unwrap().sent.unwrap().taken;
        let taken: Vec<_> = taken.into_iter().map(|taken| taken.take_over).collect();
        (report.unwrap().blocks.pop().map(|block| block.state), taken)
    };
    let text = |text: Option<&str>| Change::Instruction {
        name: "rules".to_owned(),
        text: text.map(str::to_owned),
    };
    let differs = |held: Option<&str>| Some(BlockState::Differs(text(held)));
    let applied = Some(BlockState::Applied);
    apply(&rules("x"), &[], &[]);
    assert_eq!(apply(&rules("y"), &["t1"], &[]), (applied.clone(), vec![]));
    approve(store, vec![text(Some("own"))]);
    assert_eq!(
        apply(&rules("y"), &["t1"], &[]),
        (differs(Some("own")), vec![])
    );
    for _ in 0..2 {
        let kept = apply(&rules("own"), &["t2"], &[]);
        assert_eq!(kept, (applied.clone(), vec!["t2".to_owned()]));
    }
    let left = std::slice::from_ref(&rule);
    assert_eq!(
        apply(&rules("y"), &[], left),
        (differs(Some("own")), vec![])
    );

    apply(&rules("own"), &[], &[]);
    approve(store, vec![text(None)]);
    let none = Blocks::default();
    assert_eq!(apply(&none, &["t3"], &[]), (None, vec!["t3".to_owned()]));
    assert_eq!(apply(&rules("own"), &[], left), (differs(None), vec![]));
    assert_eq!(apply(&rules("z"), &[], &[]), (differs(None), vec![]));
}

#[test]
fn a_host_keeps_what_each_workspace_sent_until_it_follows_that_one_again() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    let rule = Block {
        kind: BlockKind::Instruction,
        name: "rules".to_owned(),
    };
    let south = Follows {
        workspace: "w2".to_owned(),
        name: "South".to_owned(),
    };
    let sent = |store: &crate::store::Store| store.current().unwrap().sets.unwrap().sent;
    let apply = |follows: &Follows, taken: &[&str]| {
        let taken = taken.iter().map(|take_over| TakenBlock {
            take_over: (*take_over).to_owned(),
            block: rule.clone(),
        });
        let record = Sent {
            workspace: follows.workspace.clone(),
            blocks: Vec::new(),
            own: Vec::new(),
            taken: taken.collect(),
        };
        let sets = Sets {
            sent: Some(record.clone()),
            ..Sets::default()
        };
        store.follow(follows).unwrap();
        let applied = store.apply(follows, &rules("own"), Some(&sets), [&[], &[]], ok);
        applied.unwrap();
        assert_eq!(sent(store), Some(record.clone()));
        record
    };
    let own = Change::Instruction {
        name: "rules".to_owned(),
        text: Some("own".to_owned()),
    };
    approve(store, vec![own]);
    let north_sent = apply(&north(), &["t1"]);
    let reopened = fixture.reopen();
    reopened.follow(&south).unwrap();
    assert_eq!(sent(&reopened), None);
    let south_sent = apply(&south, &["t2"]);
    for (follows, record) in [(north(), north_sent), (south, south_sent)] {
        let reopened = fixture.reopen();
        reopened.follow(&follows).unwrap();
        assert_eq!(sent(&reopened), Some(record));
    }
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
            .apply(&north(), &github(before, "x"), None, [&[], &[]], ok)
            .unwrap();
        store.set_value("github", kind, key, "the owner's").unwrap();
        store
            .apply(&north(), &github(after.clone(), "y"), None, [&[], &[]], ok)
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
        tools: Default::default(),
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
    let take =
        |blocks: &Blocks, sets: Option<&Sets>| store.apply(&north(), blocks, sets, [&[], &[]], ok);
    take(&rules("x"), None).unwrap();
    assert_eq!(store.current().unwrap().sets, None);

    let chosen = [("read".to_owned(), true), ("write".to_owned(), false)];
    let hiring = sets(
        Some("s2"),
        vec![
            CapabilitySet {
                tools: [("docs".to_owned(), ToolChoice::Selected(chosen.into()))].into(),
                ..set("s2", "Hiring", &["screen"], &["docs", "gone"])
            },
            CapabilitySet {
                tools: [("docs".to_owned(), ToolChoice::ReadOnly)].into(),
                ..set("s1", "Everyday", &[], &["docs"])
            },
        ],
    );
    let refused = store.apply(&north(), &rules("y"), Some(&hiring), [&[], &[]], |blocks| {
        (*blocks != rules("y"))
            .then_some(())
            .ok_or("full".to_owned())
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
    let store = &fixture.store;
    let take = |sets: &Sets| store.apply(&north(), &rules("x"), Some(sets), [&[], &[]], ok);
    let many = |count: usize| -> Vec<CapabilitySet> {
        (0..count)
            .map(|n| set(&format!("s{n}"), &format!("Set {n}"), &[], &[]))
            .collect()
    };
    let entries: Vec<String> = (0..257).map(|n| format!("e{n}")).collect();
    let entries: Vec<&str> = entries.iter().map(String::as_str).collect();
    let one = |id: &str, name: &str, skills: &[&str], servers: &[&str]| {
        sets(None, vec![set(id, name, skills, servers)])
    };
    let two = |named: [(&str, &str); 2]| {
        let empty = named.map(|(id, name)| set(id, name, &[], &[]));
        sets(None, empty.into())
    };
    let tools: Vec<String> = (0..513).map(|n| format!("t{n}")).collect();
    let tools: Vec<&str> = tools.iter().map(String::as_str).collect();
    let limited = |server: &str, tools: &[&str]| {
        let tools = tools
            .iter()
            .map(|tool| ((*tool).to_owned(), true))
            .collect();
        let mut hiring = set("s", "Hiring", &[], &["docs"]);
        hiring.tools = [(server.to_owned(), ToolChoice::Selected(tools))].into();
        sets(None, vec![hiring])
    };
    for (wanted, reason) in [
        (sets(None, many(65)), "64 capability sets"),
        (one("s", "Hiring", &entries, &[]), "256"),
        (one("s", "Hiring", &[], &entries), "256"),
        (one("", "Hiring", &[], &[]), "id"),
        (one("s", " ", &[], &[]), "name"),
        (one("s", &"n".repeat(65), &[], &[]), "name"),
        (one("s", "Hir\u{202E}ing", &[], &[]), "name"),
        (one("s", "Hiring", &["../x"], &[]), "name"),
        (two([("a", "Hiring"), ("b", "hiring")]), "share"),
        (two([("a", "One"), ("a", "Two")]), "share"),
        (sets(Some("gone"), many(1)), "default"),
        (limited("docs", &["no\u{202E}te"]), "tool name"),
        (limited("docs", &[""]), "tool name"),
        (limited("docs", &tools), "512 tools"),
        (limited("../x", &[]), "name"),
    ] {
        let error = take(&wanted).unwrap_err();
        assert!(error.contains(reason), "{error} lacks {reason}");
    }
    assert_eq!(fixture.store.follows().unwrap(), None);
    take(&sets(None, many(64))).unwrap();
}

#[test]
fn sets_that_pass_the_limit_of_all_texts_are_refused() {
    let tools = |server| {
        let names = (0..512).map(|tool| (format!("{tool:0>128}"), true));
        (server, ToolChoice::Selected(names.collect()))
    };
    let servers = ["docs", "mail", "wiki"].map(str::to_owned);
    let sets = |count: usize| Sets {
        sets: (0..count)
            .map(|at| CapabilitySet {
                tools: servers.clone().map(tools).into(),
                ..set(&format!("s{at}"), &format!("Set {at}"), &[], &[])
            })
            .collect(),
        ..Sets::default()
    };
    let checked = |count| crate::config::sets::check(&sets(count), &Blocks::default());
    assert_eq!(checked(42), Ok(()));
    let refused = checked(43).unwrap_err();
    assert!(refused.contains("8 MiB"), "{refused}");
}
