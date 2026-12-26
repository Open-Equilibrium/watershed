use std::cell::RefCell;
use std::collections::BTreeMap;

use super::capabilities::{approve, keys, ok};
use super::config::{Fixture, skill};
use crate::ToolChoice;
use crate::config::{
    ApplyReport, Block, BlockKind, BlockState, Blocks, CapabilitySet, Catalog, Change, Choices,
    Follows, McpServer, Sent, SentBlock, Sets, ValueKeys, ValueKind,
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
        let [overwrite, leave] = choices.map(<[Block]>::to_vec);
        let choices = Choices {
            overwrite,
            leave,
            ..Choices::default()
        };
        self.apply_placed(workspace, wanted, sets, &choices, write, kept)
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
fn what_a_person_saw_is_replaced_only_while_all_of_it_still_stands() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    let instruction = |name: &str, text: Option<&str>| Change::Instruction {
        name: name.to_owned(),
        text: text.map(str::to_owned),
    };
    store
        .apply(&north(), &rules("x"), None, [&[], &[]], ok)
        .unwrap();
    approve(
        store,
        vec![instruction("rules", None), instruction("tone", Some("dry"))],
    );
    let replace = |seen: Vec<Change>| {
        let choices = Choices {
            seen,
            ..Choices::default()
        };
        let kept = |catalog: &Catalog| catalog.managed.clone();
        store.apply_placed(&north(), &rules("y"), None, &choices, ok, kept)
    };
    let seen = vec![instruction("rules", None), instruction("tone", Some("dry"))];

    approve(store, vec![instruction("tone", Some("warm"))]);
    let before = store.current().unwrap();
    assert_eq!(
        replace(seen).unwrap_err(),
        "Changed on this agent host since it was shown: tone. Nothing was replaced."
    );
    assert_eq!(store.current().unwrap(), before);

    replace(vec![
        instruction("rules", None),
        instruction("tone", Some("warm")),
    ])
    .unwrap();
    assert_eq!(store.current().unwrap().blocks, rules("y"));
}

#[test]
fn the_values_a_replace_deletes_are_named_and_part_of_what_was_seen() {
    let server = |args: &[&str]| McpServer::Command {
        command: "npx".to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        env: keys(&["A", "B"]),
    };
    let change = |args: &[&str]| Change::McpServer {
        name: "docs".to_owned(),
        server: Some(server(args)),
    };
    let mut wanted = Blocks::default();
    wanted
        .mcp_servers
        .insert("docs".to_owned(), server(&["docs-mcp@1.0.0"]));
    let named = |env: &[&str]| {
        let env = keys(env);
        BTreeMap::from([(
            "docs".to_owned(),
            ValueKeys {
                env,
                ..Default::default()
            },
        )])
    };
    let cases: [[&[&str]; 2]; 2] = [
        [&["docs-mcp@1.0.0", "--all"], &["A", "B"]],
        [&["docs-mcp@1.1.0"], &[]],
    ];
    for [edited, lost] in cases {
        let fixture = Fixture::new();
        let store = &fixture.store;
        let set = |key: &str| store.set_value("docs", ValueKind::Env, key, "own").unwrap();
        let ask = || {
            store
                .apply(&north(), &wanted, None, [&[], &[]], ok)
                .unwrap()
        };
        ask();
        approve(store, vec![change(edited)]);
        set("A");
        let shown = ask().deletes;
        assert_eq!(shown, named(&lost[..lost.len() / 2]));
        set("B");
        assert_eq!(ask().deletes, named(lost));
        let compared = store.compare(&north().workspace, &wanted).unwrap();
        assert_eq!(compared.deletes, named(lost));

        let replace = |deletes: BTreeMap<String, ValueKeys>| {
            let choices = Choices {
                seen: vec![change(edited)],
                deletes,
                ..Choices::default()
            };
            let kept = |catalog: &Catalog| catalog.managed.clone();
            store.apply_placed(&north(), &wanted, None, &choices, ok, kept)
        };
        let before = store.current().unwrap();
        if !lost.is_empty() {
            assert_eq!(
                replace(shown).unwrap_err(),
                "Changed on this agent host since it was shown: docs. Nothing was replaced."
            );
            assert_eq!(store.current().unwrap(), before);
        }
        let report = replace(named(lost)).unwrap();
        assert!(report.deletes.is_empty());
        let now = store.current().unwrap();
        assert_eq!(now.blocks, wanted);
        let stay = if lost.is_empty() {
            before.values
        } else {
            BTreeMap::new()
        };
        assert_eq!(now.values, stay);
    }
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
fn a_block_the_workspace_deleted_is_told_so_until_the_question_is_answered() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    let rule = [Block {
        kind: BlockKind::Instruction,
        name: "rules".to_owned(),
    }];
    let own = |text: &str| Change::Instruction {
        name: "rules".to_owned(),
        text: Some(text.to_owned()),
    };
    let none = Blocks::default();
    let apply = |blocks: &Blocks, choices: [&[Block]; 2]| {
        let report = store.apply(&north(), blocks, None, choices, ok).unwrap();
        report.newer
    };
    apply(&rules("x"), [&[], &[]]);
    approve(store, vec![own("host")]);
    assert_eq!(apply(&rules("x"), [&[], &[]]), []);
    for _ in 0..3 {
        assert_eq!(apply(&none, [&[], &rule]), rule);
        let compared = store.compare(&north().workspace, &none).unwrap();
        assert_eq!(compared.newer, rule);
    }

    assert_eq!(apply(&none, [&rule, &[]]), []);
    approve(store, vec![own("again")]);
    assert_eq!(apply(&none, [&[], &rule]), [], "never the Workspace's");
}

#[test]
fn a_host_keeps_what_each_workspace_sent_until_it_follows_that_one_again() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    let south = Follows {
        workspace: "w2".to_owned(),
        name: "South".to_owned(),
    };
    let sent = |store: &crate::store::Store| store.current().unwrap().sets.unwrap().sent;
    let apply = |follows: &Follows, own: &str| {
        let record = Sent {
            workspace: follows.workspace.clone(),
            blocks: Vec::new(),
            own: vec![own.to_owned()],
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
    let north_sent = apply(&north(), "one");
    let reopened = fixture.reopen();
    reopened.follow(&south).unwrap();
    assert_eq!(sent(&reopened), None);
    let south_sent = apply(&south, "two");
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
    assert_eq!(checked(40), Ok(()));
    let refused = checked(41).unwrap_err();
    assert!(refused.contains("8 MiB"), "{refused}");
}

#[test]
fn everything_a_host_stores_of_a_set_list_has_a_limit() {
    let long = "x".repeat(1024 * 1024);
    let checked = |sets: &Sets| crate::config::sets::check(sets, &Blocks::default());
    let ids = |name: &str, id: &str| BTreeMap::from([(name.to_owned(), id.to_owned())]);
    let sent = |workspace: &str, own: &str, name: &str, id: &str| {
        let block = Block {
            kind: BlockKind::Skill,
            name: name.to_owned(),
        };
        Some(Sent {
            workspace: workspace.to_owned(),
            blocks: vec![SentBlock {
                block,
                id: Some(id.to_owned()),
            }],
            own: vec![own.to_owned()],
        })
    };
    let none = Sets::default;
    for sets in [
        Sets {
            skill_ids: ids(&long, "a"),
            ..none()
        },
        Sets {
            skill_ids: ids("a", &long),
            ..none()
        },
        Sets {
            server_ids: ids(&long, "a"),
            ..none()
        },
        Sets {
            server_ids: ids("a", &long),
            ..none()
        },
        Sets {
            sent: sent(&long, "a", "a", "a"),
            ..none()
        },
        Sets {
            sent: sent("a", &long, "a", "a"),
            ..none()
        },
        Sets {
            sent: sent("a", "a", &long, "a"),
            ..none()
        },
        Sets {
            sent: sent("a", "a", "a", &long),
            ..none()
        },
    ] {
        let refused = checked(&sets).unwrap_err();
        assert!(refused.contains("512 KiB"), "{refused}");
    }

    let named = |kind: BlockKind| {
        (0..256).map(move |at| SentBlock {
            block: Block {
                kind,
                name: format!("{at:0>64}"),
            },
            id: Some(format!("{at:0>32}")),
        })
    };
    let kinds = [
        BlockKind::Instruction,
        BlockKind::Skill,
        BlockKind::McpServer,
    ];
    let blocks: Vec<SentBlock> = kinds.into_iter().flat_map(named).collect();
    let ids: BTreeMap<String, String> = (blocks.iter().take(256))
        .map(|sent| (sent.block.name.clone(), sent.id.clone().unwrap()))
        .collect();
    let full = Sets {
        skill_ids: ids.clone(),
        server_ids: ids,
        sent: Some(Sent {
            workspace: "a".repeat(32),
            own: blocks.iter().filter_map(|sent| sent.id.clone()).collect(),
            blocks,
        }),
        ..none()
    };
    assert_eq!(checked(&full), Ok(()));
}

#[test]
fn as_many_blocks_can_be_answered_at_once_as_a_workspace_can_send() {
    let kinds = [
        BlockKind::Instruction,
        BlockKind::Skill,
        BlockKind::McpServer,
    ];
    let block = |kind, name: String| Block { kind, name };
    let full = kinds
        .into_iter()
        .flat_map(|kind| (0..256).map(move |at| block(kind, format!("a{at}"))));
    let own = ["liquid-apps", "liquid-tables", "liquid-workspace"];
    let own = own.map(|name| block(BlockKind::Skill, name.to_owned()));
    let mut overwrite: Vec<Block> = full.chain(own).collect();
    let checked = |overwrite: &[Block]| {
        let choices = Choices {
            overwrite: overwrite.to_vec(),
            ..Choices::default()
        };
        crate::config::desired::check(&north(), &choices)
    };
    assert_eq!(checked(&overwrite), Ok(()));
    overwrite.push(block(BlockKind::Skill, "one-more".to_owned()));
    assert!(checked(&overwrite).unwrap_err().contains("771"));
}
