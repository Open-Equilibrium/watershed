use std::sync::Arc;

use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use super::fake_t3::{Fake, chunk, fail, ok};
use super::thread::{follow_answering, projection};
use super::{Dir, until};
use crate::service::sets::ThreadSets;
use crate::store::Store;
use crate::thread_sets::{self, Binding, Offered};
use crate::{
    Blocks, CapabilitySet, CarriedTools, Current, Follows, SetChoice, Sets, ThreadSet, ThreadTools,
    ToolChanges,
};

const SHELL: &str = "orchestration.subscribeShell";
const COMMAND: &str = "orchestration.dispatchCommand";

fn sets(default: Option<&str>, listed: &[(&str, &[&str], &[&str])]) -> Sets {
    let names = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    Sets {
        default: default.map(str::to_owned),
        sets: listed
            .iter()
            .map(|(id, skills, servers)| CapabilitySet {
                id: (*id).to_owned(),
                name: (*id).to_owned(),
                skills: names(skills),
                servers: names(servers),
            })
            .collect(),
        ..Sets::default()
    }
}

fn changes(skills: &[(&str, bool)], servers: &[(&str, bool)]) -> ToolChanges {
    let map = |switches: &[(&str, bool)]| {
        switches
            .iter()
            .map(|(name, on)| ((*name).to_owned(), *on))
            .collect()
    };
    ToolChanges {
        skills: map(skills),
        servers: map(servers),
    }
}

fn to(set: &str) -> Binding {
    Binding {
        set: Some(set.to_owned()),
        changes: ToolChanges::default(),
    }
}

fn row(id: &str, overrides: Value, run: Value) -> Value {
    json!({"id": id, "projectId": "p", "toolOverrides": overrides, "activeRunId": run})
}

fn listed(threads: Vec<Value>) -> Value {
    json!({"kind": "snapshot", "snapshot": {"threads": threads}})
}

fn updated(thread: Value) -> Value {
    json!({"kind": "thread.updated", "location": "active", "thread": thread})
}

fn offered(sets: Option<Sets>) -> Offered {
    let named = [("SKILL.md".to_owned(), "---\nname: Sketch\n---\n".to_owned())];
    Offered::from(Current {
        revision: 1,
        blocks: Blocks {
            skills: [("draw".to_owned(), named.into())].into(),
            ..Default::default()
        },
        values: Default::default(),
        sets,
        versions: Default::default(),
    })
}

#[test]
fn a_thread_gets_its_set_with_its_own_changes_and_an_unknown_set_gives_nothing() {
    let everyday = sets(
        Some("everyday"),
        &[("everyday", &["notes"], &["mail", "wiki"])],
    );
    let offers = offered(Some(everyday));
    let bound = Binding {
        set: Some("everyday".to_owned()),
        changes: changes(&[("draw", true)], &[("mail", false), ("wiki", true)]),
    };
    let tools = offers.tools(&bound);
    let on = [("Sketch", true), ("draw", true), ("notes", true)];
    assert_eq!(tools, changes(&on, &[("wiki", true)]));
    let shown = |bound: Option<&Binding>, actual: &ToolChanges| offers.shown(bound, actual);
    let own = ThreadTools {
        set: ThreadSet::Id("everyday".to_owned()),
        changes: changes(&[("draw", true)], &[("mail", false)]),
        pending: false,
    };
    assert_eq!(shown(Some(&bound), &tools), Some(own.clone()));
    let pending = ThreadTools {
        pending: true,
        ..own
    };
    assert_eq!(shown(Some(&bound), &ToolChanges::default()), Some(pending));

    let nothing = ToolChanges::default();
    let gone = to("deleted");
    assert_eq!(offers.tools(&gone), nothing);
    for bound in [Some(&gone), None] {
        assert_eq!(shown(bound, &nothing).unwrap().set, ThreadSet::None);
    }
    let copied = shown(None, &tools).unwrap();
    assert_eq!(copied.set, ThreadSet::Custom);
    let seen = changes(&[("draw", true), ("notes", true)], &[("wiki", true)]);
    assert_eq!(copied.changes, seen);

    let chosen = |choice| offers.chosen(&choice, ToolChanges::default());
    assert_eq!(chosen(SetChoice::Default), Some(to("everyday")));
    assert_eq!(chosen(SetChoice::None), Some(Binding::default()));
    let before = offered(None);
    assert_eq!(before.chosen(&SetChoice::Default, nothing.clone()), None);
    assert_eq!(before.shown(None, &tools), None);
}

fn apply(store: &Store, sets: &Sets) {
    let follows = Follows {
        workspace: "w1".to_owned(),
        name: "North".to_owned(),
    };
    store
        .apply(&follows, &Blocks::default(), Some(sets), &[], |_| Ok(()))
        .unwrap();
}

struct Following {
    _dir: Dir,
    store: Arc<Store>,
    tools: Arc<ThreadSets>,
    task: tokio::task::JoinHandle<Result<(), String>>,
}

impl Following {
    async fn start(fake: &Fake, bound: &[(&str, &str)], first: Option<Sets>) -> Self {
        let dir = Dir::new();
        let store = Arc::new(Store::open(&dir.join("meta-harness.sqlite")).unwrap());
        for (thread, set) in bound {
            thread_sets::set(&store.db(), thread, Some(&to(set))).unwrap();
        }
        if let Some(sets) = &first {
            apply(&store, sets);
        }
        let tools = Arc::new(ThreadSets::default());
        let task = tokio::spawn({
            let (client, store) = (fake.client().await, store.clone());
            let tools = tools.clone();
            async move { tools.follow(&client, &store, || {}).await }
        });
        Self {
            _dir: dir,
            store,
            tools,
            task,
        }
    }

    fn apply(&self, sets: Sets) {
        apply(&self.store, &sets);
        self.tools.wake();
    }
}

impl Drop for Following {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn answering(threads: Vec<Value>) -> impl Fn(&str, &Value, &str) -> Vec<Message> {
    move |tag, _, id| match tag {
        SHELL => vec![chunk(id, vec![listed(threads.clone())])],
        _ => vec![ok(id, json!({}))],
    }
}

fn pushed(fake: &Fake) -> Vec<(String, Value)> {
    fake.payloads(COMMAND)
        .into_iter()
        .map(|command| {
            assert_eq!(command["type"], "thread.tool-overrides.set");
            let thread = command["threadId"].as_str().unwrap().to_owned();
            (thread, command["toolOverrides"]["mcpServers"].clone())
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_edited_set_reaches_an_idle_thread_now_and_a_busy_one_when_its_turn_ends() {
    let mail = json!({"mcpServers": {"mail": true}});
    let fake = Fake::start(answering(vec![
        row("idle", mail.clone(), Value::Null),
        row("busy", mail.clone(), json!("run-1")),
        row("copied", mail.clone(), Value::Null),
    ]))
    .await;
    let bound = [("idle", "everyday"), ("busy", "everyday")];
    let following = Following::start(
        &fake,
        &bound,
        Some(sets(None, &[("everyday", &[], &["mail"])])),
    )
    .await;
    fake.received(SHELL, 1).await;
    following.apply(sets(None, &[("everyday", &[], &["wiki"])]));
    fake.received(COMMAND, 1).await;
    let wiki = json!({"wiki": true});
    assert_eq!(pushed(&fake), [("idle".to_owned(), wiki.clone())]);

    fake.push(SHELL, vec![updated(row("busy", mail, Value::Null))]);
    fake.received(COMMAND, 2).await;
    assert_eq!(pushed(&fake)[1], ("busy".to_owned(), wiki));

    following.apply(sets(None, &[]));
    fake.received(COMMAND, 4).await;
    assert!(
        pushed(&fake)[2..]
            .iter()
            .all(|(_, servers)| *servers == json!({}))
    );
}

#[test]
fn a_host_counts_the_threads_that_use_each_set() {
    let dir = Dir::new();
    let store = Store::open(&dir.join("meta-harness.sqlite")).unwrap();
    let db = store.db();
    for (thread, set) in [("a", "s1"), ("b", "s1"), ("c", "s2"), ("d", "s2")] {
        thread_sets::set(&db, thread, Some(&to(set))).unwrap();
    }
    thread_sets::set(&db, "e", Some(&Binding::default())).unwrap();
    thread_sets::forget(&db, "d").unwrap();
    let counted = thread_sets::counted(&db).unwrap();
    assert_eq!(counted, [("s1".to_owned(), 2), ("s2".to_owned(), 1)].into());
}

#[test]
fn a_renamed_entry_keeps_a_threads_own_change_and_a_removed_one_drops_it() {
    let dir = Dir::new();
    let store = Store::open(&dir.join("meta-harness.sqlite")).unwrap();
    let named = |servers: &[(&str, &str)], skills: &[(&str, &str)]| {
        let ids = |entries: &[(&str, &str)]| {
            let owned = |(name, id): &(&str, &str)| ((*name).to_owned(), (*id).to_owned());
            entries.iter().map(owned).collect()
        };
        Sets {
            server_ids: ids(servers),
            skill_ids: ids(skills),
            ..sets(None, &[])
        }
    };
    apply(
        &store,
        &named(&[("mail", "m1"), ("wiki", "w1")], &[("review", "r1")]),
    );
    let own = Binding {
        set: None,
        changes: changes(
            &[("review", false), ("repo-skill", true)],
            &[("mail", false), ("wiki", true)],
        ),
    };
    thread_sets::set(&store.db(), "thread-1", Some(&own)).unwrap();
    let bound = || {
        thread_sets::bound(&store.db(), "thread-1")
            .unwrap()
            .unwrap()
    };

    apply(
        &store,
        &named(&[("post", "m1"), ("mail", "w1")], &[("audit", "r1")]),
    );
    assert_eq!(
        bound().changes,
        changes(
            &[("audit", false), ("repo-skill", true)],
            &[("post", false), ("mail", true)]
        )
    );
    apply(&store, &named(&[("post", "m1")], &[]));
    assert_eq!(
        bound().changes,
        changes(&[("repo-skill", true)], &[("post", false)])
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_switch_shows_at_once_and_a_refused_one_returns_t3_s_words_and_keeps_the_set() {
    const BUSY: &str = "Tools can change once the thread's current work finishes.";
    let refusal = json!([{"_tag": "Fail", "error": {"message": BUSY}}]);
    let (_fake, thread) = follow_answering(projection(json!({})), 1, move |_, command, id| {
        let busy = command["toolOverrides"]["mcpServers"]["wiki"] == true;
        vec![if busy {
            fail(id, refusal.clone())
        } else {
            ok(id, json!({}))
        }]
    })
    .await;
    let dir = Dir::new();
    let store = Store::open(&dir.join("meta-harness.sqlite")).unwrap();
    let offered = offered(Some(sets(
        None,
        &[("everyday", &[], &["mail"]), ("hiring", &[], &["wiki"])],
    )));
    let threads = ThreadSets::default();
    for (set, answer) in [("everyday", Ok(())), ("hiring", Err(BUSY.to_owned()))] {
        let wanted = to(set);
        let switched = threads.switch(&store, &offered, &thread, Some(&wanted));
        assert_eq!(switched.await, answer);
        let bound = thread_sets::bound(&store.db(), "thread-1").unwrap();
        assert_eq!(bound, Some(to("everyday")));
        assert_eq!(thread.tools(), changes(&[], &[("mail", true)]));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_first_sets_bind_existing_threads_and_agents_to_the_default_once() {
    let none = || row("none", json!({}), Value::Null);
    let fake = Fake::start(answering(vec![
        row("old", json!({}), Value::Null),
        none(),
        row("copied", json!({"mcpServers": {"mail": true}}), Value::Null),
    ]))
    .await;
    let following = Following::start(&fake, &[], None).await;
    let db = || following.store.db();
    thread_sets::set(&db(), "none", Some(&Binding::default())).unwrap();
    let new = super::agents::new_agent(crate::Permissions::Auto);
    let agent = crate::agents::create(&db(), &following._dir, &new, "fresh").unwrap();
    fake.received(SHELL, 1).await;
    following.apply(sets(Some("everyday"), &[("everyday", &[], &["mail"])]));
    fake.received(COMMAND, 1).await;
    assert_eq!(pushed(&fake), [("old".to_owned(), json!({"mail": true}))]);
    let bound = |thread: &str| thread_sets::bound(&following.store.db(), thread).unwrap();
    assert_eq!(bound("fresh"), Some(to("everyday")));
    assert_eq!(bound("none"), Some(Binding::default()));
    assert_eq!(bound("copied"), None);
    let agent = crate::agents::get(&db(), &following._dir, &agent.id).unwrap();
    assert_eq!(agent.unwrap().set.as_deref(), Some("everyday"));

    fake.push(SHELL, vec![updated(row("later", json!({}), Value::Null))]);
    following.apply(sets(Some("everyday"), &[("everyday", &[], &["wiki"])]));
    until("the edited set".to_owned(), || pushed(&fake).len() == 2).await;
    assert_eq!(bound("later"), None, "T3's own new threads get no set");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_apply_switches_idle_threads_on_before_it_returns() {
    let idle = row("idle", json!({}), Value::Null);
    let fake = Fake::start(answering(vec![idle])).await;
    let dir = Dir::new();
    let store = Store::open(&dir.join("meta-harness.sqlite")).unwrap();
    let everyday: &[(&str, &[&str], &[&str])] = &[("everyday", &[], &["mail"])];
    apply(&store, &sets(Some("everyday"), everyday));
    let (threads, client) = (ThreadSets::default(), fake.client().await);
    threads.settle(&client, &store).await.unwrap();
    assert_eq!(pushed(&fake), [("idle".to_owned(), json!({"mail": true}))]);
}

#[test]
fn a_moved_thread_keeps_a_set_its_new_host_knows_and_otherwise_says_that_it_has_none() {
    let dir = Dir::new();
    let store = Store::open(&dir.join("meta-harness.sqlite")).unwrap();
    let carried = |workspace: &str, set: Option<&str>| CarriedTools {
        workspace: workspace.to_owned(),
        set: set.map(str::to_owned),
        changes: changes(&[], &[("beta", true)]),
    };
    let mut offered = Offered::default();
    let arrive = |offered: &Offered, thread: &str, carried: CarriedTools| {
        thread_sets::arrive(&store.db(), offered, Some("w1"), thread, 2, carried).unwrap();
        let bound = thread_sets::bound(&store.db(), thread).unwrap();
        (bound, thread_sets::notice(&store.db(), thread).unwrap())
    };
    let known = carried("w1", Some("everyday"));
    let without_sets = arrive(&offered, "t", known.clone());
    assert_eq!(without_sets, (None, None));

    offered.sets = Some(sets(None, &[("everyday", &[], &["alpha"])]));
    let nothing = Some(Binding::default());
    let own = |set: Option<&str>| Binding {
        set: set.map(str::to_owned),
        changes: changes(&[], &[("beta", true)]),
    };
    for (thread, carried, bound, notice) in [
        ("known", known, Some(own(Some("everyday"))), None),
        ("none", carried("w1", None), Some(own(None)), None),
        (
            "gone",
            carried("w1", Some("gone")),
            nothing.clone(),
            Some(2),
        ),
        ("other", carried("w2", Some("everyday")), nothing, Some(2)),
    ] {
        assert_eq!(
            arrive(&offered, thread, carried),
            (bound, notice),
            "{thread}"
        );
    }
    let again = arrive(&offered, "known", carried("w1", Some("gone")));
    assert_eq!(
        again,
        (Some(own(Some("everyday"))), None),
        "a replay changes nothing"
    );
}
