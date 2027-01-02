use std::cell::{Cell, RefCell};

use super::Dir;
use crate::config::{
    Action, Block, BlockKind, Blocks, Change, ChangeDirection, Difference, Follows, McpServer,
    Proposed, diff_blocks,
};
use crate::store::Store;

pub(super) struct Fixture {
    pub(super) store: Store,
    dir: Dir,
}

impl Fixture {
    pub(super) fn new() -> Self {
        let dir = Dir::new();
        let store = Store::open(&dir.join("meta-harness.sqlite")).unwrap();
        Self { store, dir }
    }

    pub(super) fn reopen(&self) -> Store {
        Store::open(&self.dir.join("meta-harness.sqlite")).unwrap()
    }

    pub(super) fn dir(&self) -> &std::path::Path {
        &self.dir
    }

    pub(super) fn raw(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.dir.join("meta-harness.sqlite")).unwrap()
    }
}

pub(super) fn instruction(name: &str, text: &str) -> Change {
    Change::Instruction {
        name: name.to_owned(),
        text: Some(text.to_owned()),
    }
}

pub(super) fn skill(name: &str) -> Change {
    skill_files(name, &[("SKILL.md", &front_named(&format!("{name}-x")))])
}

fn front_named(name: &str) -> String {
    format!("---\nname: {name}\n---\nDo it.")
}

fn skill_files(name: &str, pairs: &[(&str, &str)]) -> Change {
    Change::Skill {
        name: name.to_owned(),
        files: Some(
            pairs
                .iter()
                .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
                .collect(),
        ),
    }
}

fn server(name: &str) -> Change {
    command_server(name, "/usr/local/bin/docs-mcp", &["DOCS_ROOT"])
}

pub(super) fn command_server(name: &str, command: &str, env: &[&str]) -> Change {
    Change::McpServer {
        name: name.to_owned(),
        server: Some(McpServer::Command {
            command: command.to_owned(),
            args: vec!["--stdio".to_owned()],
            env: env.iter().map(|key| (*key).to_owned()).collect(),
        }),
    }
}

pub(super) fn url_server(url: &str, headers: &[&str]) -> Change {
    Change::McpServer {
        name: "m".to_owned(),
        server: Some(McpServer::Url {
            url: url.to_owned(),
            headers: headers.iter().map(|key| (*key).to_owned()).collect(),
        }),
    }
}

pub(super) fn propose(store: &Store, changes: Vec<Change>) -> u64 {
    store
        .propose("cli", "change", Proposed::Changes(changes))
        .unwrap()
}

#[test]
fn a_proposal_takes_effect_only_once_approved_and_every_step_is_logged() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    assert_eq!(store.current().unwrap().revision, 0);

    let number = propose(
        store,
        vec![
            instruction("Code review", "Run the tests."),
            skill("review"),
            server("docs"),
        ],
    );
    assert_eq!(store.current().unwrap().blocks, Blocks::default());
    let pending: Vec<u64> = store.pending().unwrap().iter().map(|p| p.number).collect();
    assert_eq!(pending, vec![number]);

    let current = store.approve("liquid", number, |_| Ok(())).unwrap();
    assert_eq!(current.revision, 1);
    assert_eq!(current.blocks.instructions["Code review"], "Run the tests.");
    assert!(current.blocks.skills["review"].contains_key("SKILL.md"));
    assert!(current.blocks.mcp_servers.contains_key("docs"));
    assert!(store.pending().unwrap().is_empty());

    let log: Vec<_> = store
        .log()
        .unwrap()
        .into_iter()
        .map(|e| (e.client, e.action, e.proposal, e.revision))
        .collect();
    assert_eq!(
        log,
        vec![
            ("cli".to_owned(), Action::Proposed, number, None),
            ("liquid".to_owned(), Action::Approved, number, Some(1)),
        ]
    );
    assert_eq!(fixture.reopen().current().unwrap(), current);
    let approved = number;
    let rejected = propose(store, vec![instruction("b", "y")]);
    store.reject("cli", rejected).unwrap();
    for number in [approved, rejected, 99] {
        assert!(
            store.approve("cli", number, |_| Ok(())).is_err(),
            "{number}"
        );
        assert!(store.reject("cli", number).is_err(), "{number}");
    }
    let current = store.current().unwrap();
    assert_eq!(current.revision, 1);
    assert!(!current.blocks.instructions.contains_key("b"));
    assert!(store.propose("cli", "back", Proposed::Restore(1)).is_err());
    let raw = fixture.raw();
    for statement in [
        "DELETE FROM log",
        "UPDATE log SET client = 'agent'",
        "DELETE FROM revision",
        "UPDATE revision SET blocks = '{}'",
        "UPDATE proposal SET summary = 'other'",
        "DELETE FROM proposal",
    ] {
        assert!(raw.execute(statement, []).is_err(), "{statement}");
    }
}

#[test]
fn an_edit_stores_what_changed_and_every_revision_stays_readable() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    let long = |name: &str, text: &str| {
        let text = format!("{}{text}", front_named(name));
        skill_files(name, &[("SKILL.md", &text), ("notes.md", &text)])
    };
    let names: Vec<String> = (0..40).map(|n| format!("skill-{n}")).collect();
    let old = Blocks {
        skills: names.iter().map(|n| (n.clone(), [].into())).collect(),
        ..Blocks::default()
    };
    let raw = fixture.raw();
    raw.execute(
        "INSERT INTO revision (number, blocks) VALUES (1, ?1)",
        [serde_json::to_string(&old).unwrap()],
    )
    .unwrap();
    assert_eq!(fixture.reopen().current().unwrap().blocks, old);

    let body = "x".repeat(10_000);
    let first = names.iter().map(|name| long(name, &body)).collect();
    let mut revisions = vec![(1, old)];
    let follows = Follows {
        workspace: "w".to_owned(),
        name: "W".to_owned(),
    };
    let edit = |changes: Vec<Change>| {
        let mut wanted = store.current().unwrap().blocks;
        for change in changes {
            crate::config::apply(&mut wanted, change);
        }
        let all: Vec<Block> = (wanted.skills.keys())
            .map(|name| Block {
                kind: BlockKind::Skill,
                name: name.clone(),
            })
            .collect();
        let report = store
            .apply(&follows, &wanted, None, [&all, &[]], |_| Ok(()))
            .unwrap();
        (report.revision, wanted)
    };
    revisions.push(edit(first));
    let size = || std::fs::metadata(fixture.dir().join("meta-harness.sqlite")).unwrap();
    let before = size().len();
    for n in 0..10 {
        revisions.push(edit(vec![long("skill-7", &format!("{body}{n}"))]));
    }
    let grown = (size().len() - before) / 10;
    assert!(grown < 80_000, "{grown} bytes for one edited skill");

    let store = fixture.reopen();
    assert_eq!(store.current().unwrap().blocks, revisions[11].1);
    for (number, blocks) in revisions.into_iter().rev().skip(1) {
        let proposal = store.propose("cli", "back", Proposed::Restore(number));
        let restored = store.approve("cli", proposal.unwrap(), |_| Ok(())).unwrap();
        assert_eq!(restored.blocks, blocks, "revision {number}");
        assert_eq!(store.current().unwrap().blocks, blocks);
    }
    assert!(raw.execute("DELETE FROM stored_block", []).is_err());
}

#[test]
fn an_invalid_change_is_refused_with_its_reason() {
    let fixture = Fixture::new();
    let big = "x".repeat(300 * 1024);
    let file = |path| skill_files("s", &[("SKILL.md", "x"), (path, "x")]);
    let clash = |a, b| skill_files("s", &[("SKILL.md", "x"), (a, "x"), (b, "x")]);
    let cases = [
        (instruction("", "x"), "name"),
        (instruction(" a", "x"), "name"),
        (instruction("a ", "x"), "name"),
        (instruction("a\nb", "x"), "name"),
        (instruction("a/b", "x"), "name"),
        (instruction("a\\b", "x"), "name"),
        (instruction("a\u{200B}b", "x"), "name"),
        (instruction("a\u{202E}b", "x"), "name"),
        (instruction(&"n".repeat(65), "x"), "name"),
        (skill("a b"), "name"),
        (instruction("a", &big), "too large"),
        (skill_files("s", &[("README.md", "x")]), "SKILL.md"),
        (
            skill_files("s", &[("SKILL.md", &front_named("deploy it"))]),
            "deploy it",
        ),
        (
            skill_files("s", &[("SKILL.md", &front_named(">-"))]),
            "name",
        ),
        (file("notes.md."), "must be relative"),
        (file("../escape"), "path"),
        (file("/etc/x"), "path"),
        (clash("x", "x/y"), "clash"),
        (clash("A/b", "a"), "clash"),
        (command_server("m", "", &[]), "command"),
        (command_server("m", "x", &["BAD KEY"]), "variable"),
        (url_server("file:///etc/passwd", &[]), "http"),
        (url_server("https://x", &["Bad: header"]), "header"),
    ];
    for (change, reason) in cases {
        let error = fixture
            .store
            .propose("cli", "bad", Proposed::Changes(vec![change.clone()]))
            .expect_err(&format!("{change:?}"));
        assert!(error.contains(reason), "{error} lacks {reason}");
    }
    assert!(fixture.store.pending().unwrap().is_empty());

    let both = propose(&fixture.store, vec![skill("review"), skill("Review")]);
    let error = fixture.store.approve("cli", both, |_| Ok(())).unwrap_err();
    assert!(error.contains("only in case"), "{error}");
    for name in ["Review", "\"review-X\" # mine"] {
        let other = skill_files("other", &[("SKILL.md", &front_named(name))]);
        let both = propose(&fixture.store, vec![skill("review"), other]);
        let error = fixture.store.approve("cli", both, |_| Ok(())).unwrap_err();
        assert!(
            error.contains("review") && error.contains("other"),
            "{error}"
        );
    }
    let own = skill_files("Deploy", &[("SKILL.md", &front_named("deploy"))]);
    let own = propose(&fixture.store, vec![own]);
    fixture.store.approve("cli", own, |_| Ok(())).unwrap();
}

#[test]
fn a_failure_after_the_homes_took_the_revision_puts_the_current_one_back() {
    for fault in ["revision", "log", "commit", "homes"] {
        let fixture = Fixture::new();
        let store = &fixture.store;
        let number = propose(store, vec![instruction("rules", "x")]);
        let raw = fixture.raw();
        match fault {
            "commit" => raw
                .execute_batch("BEGIN; SELECT count(*) FROM revision;")
                .unwrap(),
            "homes" => {}
            table => raw
                .execute_batch(&format!(
                    "CREATE TRIGGER refuse BEFORE INSERT ON {table} \
                     BEGIN SELECT RAISE(ABORT, 'refused'); END;"
                ))
                .unwrap(),
        }
        let before = store.current().unwrap();
        let written = RefCell::new(Vec::new());
        let result = store.approve("cli", number, |blocks| {
            written.borrow_mut().push(blocks.clone());
            if fault == "homes" && !blocks.instructions.is_empty() {
                Err("The disk is full.".to_owned())
            } else {
                Ok(())
            }
        });
        let error = result.expect_err(fault);
        if fault == "homes" {
            assert_eq!(error, "The disk is full.");
        }
        let written = written.into_inner();
        assert_eq!(written.len(), 2, "{fault}");
        assert_eq!(written.last(), Some(&before.blocks), "{fault}");
        assert_eq!(store.current().unwrap(), before, "{fault}");
        assert_eq!(store.pending().unwrap().len(), 1, "{fault}");
        assert_eq!(store.log().unwrap().len(), 1, "{fault}");
    }
}

#[test]
fn a_failed_rollback_leaves_the_homes_unreconciled_until_an_approval_writes_them() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    let first = propose(store, vec![instruction("rules", "x")]);
    let second = propose(store, vec![instruction("more", "y")]);
    let raw = fixture.raw();
    raw.execute_batch(
        "CREATE TRIGGER refuse BEFORE INSERT ON revision BEGIN SELECT RAISE(ABORT, 'refused'); END;",
    )
    .unwrap();
    let calls = Cell::new(0);
    let failed = store.approve("cli", first, |_| {
        calls.set(calls.get() + 1);
        if calls.get() == 1 {
            Ok(())
        } else {
            Err("the homes refuse writes".to_owned())
        }
    });
    let error = failed.unwrap_err();
    assert!(
        error.contains("refused") && error.contains("the homes refuse writes"),
        "{error}"
    );
    assert!(!store.reconciled());

    raw.execute_batch("DROP TRIGGER refuse").unwrap();
    let refused = store
        .approve("cli", second, |_| Err("the homes refuse writes".to_owned()))
        .unwrap_err();
    assert!(refused.contains("the homes refuse writes"), "{refused}");
    assert!(!store.reconciled());

    let written = RefCell::new(Vec::new());
    store
        .approve("cli", second, |blocks| {
            written.borrow_mut().push(blocks.clone());
            Ok(())
        })
        .unwrap();
    let written = written.into_inner();
    assert_eq!(written.len(), 1);
    assert!(written[0].instructions.contains_key("more"));
    assert!(store.reconciled());
    assert_eq!(store.current().unwrap().revision, 1);
    store.set_reconciled(false);
    let revert = store
        .propose("cli", "back to the start", Proposed::Restore(0))
        .unwrap();
    let written = RefCell::new(Vec::new());
    let approved = store
        .approve("cli", revert, |blocks| {
            written.borrow_mut().push(blocks.clone());
            if blocks.instructions.is_empty() {
                Ok(())
            } else {
                Err("the homes refuse revision 1".to_owned())
            }
        })
        .unwrap();
    assert_eq!(approved.revision, 2);
    assert!(store.reconciled());
    assert_eq!(written.into_inner(), vec![Blocks::default()]);
}

#[test]
fn a_diff_names_each_change_with_its_direction_and_identical_blocks_need_none() {
    use ChangeDirection::*;
    let blocks = |changes: Vec<Change>| {
        let mut blocks = Blocks::default();
        for change in changes {
            crate::config::apply(&mut blocks, change);
        }
        blocks
    };
    let from = blocks(vec![
        instruction("rules", "x"),
        skill("review"),
        server("docs"),
    ]);
    let to = blocks(vec![
        instruction("rules", "y"),
        instruction("notes", "z"),
        server("docs"),
        server("old"),
    ]);
    let change = |direction, change| Difference { direction, change };
    assert!(diff_blocks(&from, &from).is_empty());
    assert_eq!(
        diff_blocks(&from, &to),
        vec![
            change(Replace, instruction("rules", "x")),
            change(
                Remove,
                Change::Instruction {
                    name: "notes".into(),
                    text: None
                }
            ),
            change(Add, skill("review")),
            change(
                Remove,
                Change::McpServer {
                    name: "old".into(),
                    server: None
                }
            ),
        ]
    );
}

#[test]
fn a_change_with_an_unknown_field_is_refused_instead_of_read_as_a_removal() {
    for text in [
        r#"{"instruction":{"name":"style","txt":"Be verbose."}}"#,
        r#"{"instruction":{"name":"style","text":"Be verbose.","extra":1}}"#,
        r#"{"skill":{"name":"review","files":null,"extra":1}}"#,
        r#"{"mcp_server":{"name":"docs","server":{"url":"https://x","extra":1}}}"#,
        r#"{"mcp_server":{"name":"docs","server":{"url":"https://x","command":"x"}}}"#,
        r#"{"mcp_server":{"name":"docs","server":{"url":"https://x","env":{"A":null}}}}"#,
        r#"{"mcp_server":{"name":"docs","server":{"command":"x","headers":{"A":null}}}}"#,
        r#"{"mcp_server":{"name":"docs","server":{"args":[]}}}"#,
        r#"{"extra":1}"#,
        r#"{"mcp_server":{"name":"docs","server":{"command":"a","command":"b"}}}"#,
    ] {
        assert!(serde_json::from_str::<Change>(text).is_err(), "{text}");
    }
    let removal: Change =
        serde_json::from_str(r#"{"instruction":{"name":"style","text":null}}"#).unwrap();
    assert_eq!(
        removal,
        Change::Instruction {
            name: "style".to_owned(),
            text: None
        }
    );
}

#[test]
fn current_store_keeps_approved_and_pending_changes_on_reopen() {
    let home = Dir::new();
    let path = home.join("meta-harness.sqlite");
    let store = Store::open(&path).unwrap();
    let first = propose(&store, vec![instruction("rules", "one")]);
    let current = store.approve("cli", first, |_| Ok(())).unwrap();
    let pending = propose(&store, vec![instruction("rules", "two")]);
    drop(store);

    crate::check_databases(&home).unwrap();
    let store = Store::open(&path).unwrap();
    assert_eq!(store.current().unwrap(), current);
    let next = store.approve("cli", pending, |_| Ok(())).unwrap();
    assert_eq!(next.blocks.instructions["rules"], "two");
    assert_eq!(next.revision, current.revision + 1);
}

#[test]
fn a_store_of_another_form_or_a_damaged_one_is_refused_unchanged_with_its_folder_named() {
    for form in [
        "PRAGMA user_version = 0",
        "PRAGMA user_version = 2",
        "PRAGMA user_version = 3",
        "PRAGMA user_version = 99",
        "DROP TABLE agent_unreverted",
        "ALTER TABLE agent_profile DROP COLUMN noticed",
        "DROP TRIGGER log_no_DELETE",
    ] {
        let home = Dir::new();
        let path = home.join("meta-harness.sqlite");
        let store = Store::open(&path).unwrap();
        propose(&store, vec![instruction("rules", "keep")]);
        store.db().execute_batch(form).unwrap();
        drop(store);
        let before = std::fs::read(&path).unwrap();
        let aside = format!("move the folder {} aside", home.display());
        let checked = crate::check_databases(&home).unwrap_err();
        let opened = Store::open(&path).err().unwrap();
        for refused in [checked, opened] {
            assert!(refused.contains(&aside), "{form}: {refused}");
            assert_eq!(refused.matches(". ").count(), 0, "{refused}");
        }
        assert!(std::fs::read(&path).unwrap() == before, "{form}");
    }
}

#[test]
fn skill_approval_requires_the_reviewed_revision() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    let pending = propose(store, vec![skill("review")]);
    let other = propose(store, vec![instruction("guide", "later")]);
    store.approve("cli", other, |_| Ok(())).unwrap();
    let digest = store.pending().unwrap().remove(0).proposed.digest();
    assert!(store.approve("cli", pending, |_| Ok(())).is_err());
    assert!(
        store
            .approve_reviewed("liquid", pending, Some((0, &digest)), |_| Ok(()))
            .is_err()
    );
    store
        .approve_reviewed("liquid", pending, Some((1, &digest)), |_| Ok(()))
        .unwrap();
    assert!(
        store
            .current()
            .unwrap()
            .blocks
            .skills
            .contains_key("review")
    );
}

#[test]
fn refused_skill_files_are_named() {
    let fixture = Fixture::new();
    for body in ["binary\0".to_owned(), "x".repeat(262145)] {
        let change = skill_files("review", &[("SKILL.md", "go"), ("bad.py", &body)]);
        let error = fixture
            .store
            .propose("cli", "change", Proposed::Changes(vec![change]))
            .unwrap_err();
        assert!(error.contains("bad.py"), "{error}");
    }
}

#[test]
fn only_the_proposal_shown_can_be_approved() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    let number = propose(store, vec![skill("guide")]);
    let shown = store.pending().unwrap().remove(0).proposed;
    let other = propose(store, vec![skill("other")]);
    assert!(
        store
            .approve_reviewed("liquid", other, Some((0, &shown.digest())), |_| Ok(()))
            .is_err()
    );
    assert!(store.current().unwrap().blocks.skills.is_empty());
    store
        .approve_reviewed("liquid", number, Some((0, &shown.digest())), |_| Ok(()))
        .unwrap();
    assert!(store.current().unwrap().blocks.skills.contains_key("guide"));
}

#[test]
fn the_host_records_only_well_formed_claims_outside_the_skill() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    let submit = |repository: &str, commit: &str, license: &str| {
        let source = crate::SkillSource {
            repository: repository.to_owned(),
            commit: commit.to_owned(),
            license: Some(license.to_owned()),
        };
        store.submit(
            "cli",
            "guide",
            crate::Submission {
                reviewed_import: None,
                changes: vec![skill("guide")],
                sources: [("guide".to_owned(), source)].into(),
            },
        )
    };
    let url = "https://example.org/studio/guide";
    let commit = "a".repeat(40);
    assert!(submit("https://someone@example.org/guide", &commit, "MIT").is_err());
    assert!(submit("https://ex\u{430}mple.org/studio/guide", &commit, "MIT").is_err());
    assert!(submit(url, "abc", "MIT").is_err());
    assert!(submit(url, &commit, "MIT\u{202e}").is_err());
    let number = submit(url, &commit, "MIT").unwrap();
    let Proposed::Sourced {
        base_revision,
        sources,
        ..
    } = store.pending().unwrap().remove(0).proposed
    else {
        panic!()
    };
    assert_eq!(
        (base_revision, sources["guide"].repository.as_str()),
        (0, url)
    );
    let installed = store.approve("cli", number, |_| Ok(())).unwrap();
    assert_eq!(installed.blocks.skills["guide"].len(), 1);
}

#[test]
fn an_oversize_skill_revision_never_enters_the_review_queue() {
    let fixture = Fixture::new();
    let mut files = std::collections::BTreeMap::from([("SKILL.md".to_owned(), "go".to_owned())]);
    for i in 0..32 {
        files.insert(format!("{i}.txt"), "x".repeat(256 * 1024));
    }
    let change = Change::Skill {
        name: "large".to_owned(),
        files: Some(files),
    };
    assert!(
        fixture
            .store
            .propose("cli", "guide", Proposed::Changes(vec![change]))
            .is_err()
    );
    assert!(fixture.store.pending().unwrap().is_empty());
}

#[test]
fn pending_changes_survive_only_unrelated_edits() {
    use super::capabilities::{approve, ok};
    let fixture = Fixture::new();
    let store = &fixture.store;
    approve(store, vec![instruction("a", "first")]);
    let restore = store.propose("cli", "back", Proposed::Restore(0)).unwrap();
    let a = propose(store, vec![instruction("a", "pending")]);
    let b = propose(store, vec![instruction("b", "pending")]);
    approve(store, vec![instruction("a", "later")]);
    let store = fixture.reopen();
    store.approve("cli", b, ok).unwrap();
    for pending in [a, restore] {
        assert!(store.approve("cli", pending, ok).is_err());
    }
    assert_eq!(store.current().unwrap().blocks.instructions["a"], "later");
}
