use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use rusqlite::Connection;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use super::config::command_server;
use super::fake_t3::{Fake, chunk, fail, ok};
use super::thread::{event, follow_answering, projection};
use super::{Dir, until};
use crate::config::sets::{load as load_sets, save as save_sets};
use crate::config::{Choices, Homes, Managed, tools::intended};
use crate::host::{HostThread, thread_summary};
use crate::service::config::Tools;
use crate::service::sets::ThreadSets;
use crate::service::tools::{Maker, maker};
use crate::store::Store;
use crate::t3::Client;
use crate::thread_sets::{self, Binding, Offered};
use crate::{
    Block, BlockKind, Blocks, CapabilitySet, CarriedTools, Ceilings, Change, Follows, McpServer,
    Sent, SetChoice, Sets, ThreadSet, ThreadTools, ToolChanges,
};

pub(super) const SHELL: &str = "orchestration.subscribeShell";
pub(super) const COMMAND: &str = "orchestration.dispatchCommand";
const BOTH: &[(&str, &[&str], &[&str])] =
    &[("everyday", &[], &["mail"]), ("hiring", &[], &["wiki"])];
pub(super) const BUSY: &str = "Tools can change once the thread's current work finishes.";

pub(super) fn sets(default: Option<&str>, listed: &[(&str, &[&str], &[&str])]) -> Sets {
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

pub(super) fn changes(skills: &[(&str, bool)], servers: &[(&str, bool)]) -> ToolChanges {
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

pub(super) fn to(set: &str) -> Binding {
    Binding {
        set: Some(set.to_owned()),
        ..Binding::default()
    }
}

pub(super) fn row(id: &str, overrides: Value, run: Value) -> Value {
    json!({"id": id, "projectId": "p", "toolOverrides": overrides, "activeRunId": run})
}

pub(super) fn listed(threads: Vec<Value>) -> Value {
    json!({"kind": "snapshot", "snapshot": {"threads": threads}})
}

pub(super) fn none() -> Value {
    json!({"#none": true})
}

fn emptied(id: &str) -> Value {
    row(id, json!({"mcpServers": none()}), Value::Null)
}

fn updated(thread: Value) -> Value {
    json!({"kind": "thread.updated", "location": "active", "thread": thread})
}

fn at(sequence: u64, mut item: Value) -> Value {
    if item["snapshot"].is_object() {
        item["snapshot"]["snapshotSequence"] = sequence.into();
    } else {
        item["sequence"] = sequence.into();
    }
    item
}

fn managed(sets: &Sets) -> (Managed, Blocks) {
    let every = sets.sets.iter();
    let mut blocks = Blocks::default();
    let mut managed = Managed {
        skills: every.clone().flat_map(|set| set.skills.clone()).collect(),
        ..Default::default()
    };
    for name in every.flat_map(|set| &set.servers) {
        let server = running(name);
        managed.servers.insert(name.clone(), intended(&server));
        blocks.mcp_servers.insert(name.clone(), server);
    }
    (managed, blocks)
}

fn offered(sets: Option<Sets>) -> Offered {
    let named = [("SKILL.md".to_owned(), "---\nname: Sketch\n---\n".to_owned())];
    let (mut managed, mut blocks) = managed(&sets.clone().unwrap_or_default());
    managed
        .skills
        .extend(["draw".to_owned(), "Sketch".to_owned()]);
    blocks.skills.insert("draw".to_owned(), named.into());
    Offered::of(sets, &blocks, managed, Ceilings::default())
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
        ..Binding::default()
    };
    let tools = offers.tools(&bound);
    let on = [("Sketch", true), ("draw", true), ("notes", true)];
    assert_eq!(tools, changes(&on, &[("wiki", true)]));
    let shown = |bound: Option<&Binding>, actual: &ToolChanges| offers.shown(bound, actual);
    let own = ThreadTools {
        set: ThreadSet::Id("everyday".to_owned()),
        changes: changes(&[("draw", true)], &[("mail", false)]),
        pending: false,
        reaches_lost: false,
    };
    assert_eq!(shown(Some(&bound), &tools), Some(own.clone()));
    let pending = ThreadTools {
        pending: true,
        ..own
    };
    assert_eq!(shown(Some(&bound), &ToolChanges::default()), Some(pending));

    let nothing = ToolChanges::default();
    let gone = to("deleted");
    assert_eq!(offers.tools(&gone), changes(&[], &[("#none", true)]));
    let emptied = shown(None, &offers.tools(&gone)).unwrap();
    assert_eq!((emptied.set, emptied.pending), (ThreadSet::None, false));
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
    assert_eq!(before.chosen(&SetChoice::Default, nothing), None);
    assert_eq!(before.shown(None, &tools), None);
}

#[test]
fn a_thread_t3_made_names_the_thread_it_came_from() {
    let message = |by: &str, at: &str, from: &str| json!({"createdBy": by, "createdAt": at, "senderThreadId": from});
    let made_over = |link: Value, by: &str, parent: Value, messages: &[Value]| {
        maker(&json!({
            "thread": {"createdBy": by, "lineage": {"parentThreadId": parent}, "linkOrigin": link},
            "messages": messages,
        }))
    };
    let made =
        |by: &str, parent: Value, messages: &[Value]| made_over(Value::Null, by, parent, messages);
    let first = message("agent", "2026-01-01T00:00:00Z", "parent");
    let later = message("agent", "2026-01-02T00:00:00Z", "other");
    let parent = Maker::Thread("parent".to_owned());
    assert_eq!(made("agent", json!("parent"), &[]), parent);
    assert_eq!(made("agent", Value::Null, &[later, first.clone()]), parent);
    assert_eq!(made("agent", Value::Null, &[]), Maker::Person);
    let one = [first];
    assert_eq!(made("user", Value::Null, &one), Maker::Person);
    let link = || json!({"sessionId": "s", "label": "a", "access": "auto"});
    for by in ["user", "agent"] {
        let arrived = made_over(link(), by, Value::Null, &one);
        assert_eq!(arrived, Maker::Unknown, "{by}: only its own host knows");
    }
    let copy = made_over(link(), "user", json!("parent"), &[]);
    assert_eq!(copy, parent, "a fork of an arrived thread");
}

pub(super) fn north() -> Follows {
    Follows {
        workspace: "w1".to_owned(),
        name: "North".to_owned(),
    }
}

pub(super) fn apply(store: &Store, sets: &Sets) {
    let north = north();
    let (managed, blocks) = managed(sets);
    store.hold(&managed).unwrap();
    store
        .apply_placed(
            &north,
            &blocks,
            Some(sets),
            &Choices::default(),
            |_| Ok(()),
            None,
        )
        .unwrap();
}

pub(super) fn opened() -> (Dir, Store) {
    let dir = Dir::new();
    let store = Store::open(&dir.join("meta-harness.sqlite")).unwrap();
    (dir, store)
}

pub(super) struct Following {
    _dir: Dir,
    pub(super) store: Arc<Store>,
    pub(super) tools: Arc<ThreadSets>,
    pub(super) client: Client,
    announced: Arc<AtomicUsize>,
    task: tokio::task::JoinHandle<Result<(), String>>,
}

impl Following {
    pub(super) async fn start(fake: &Fake, bound: &[(&str, &str)], first: Option<Sets>) -> Self {
        let (dir, store) = opened();
        let store = Arc::new(store);
        for (thread, set) in bound {
            thread_sets::set(&store.db(), thread, Some(&to(set))).unwrap();
        }
        if let Some(sets) = &first {
            apply(&store, sets);
        }
        let tools = Arc::new(ThreadSets::default());
        let client = fake.client().await;
        let announced = Arc::new(AtomicUsize::new(0));
        let task = tokio::spawn({
            let (client, store) = (client.clone(), store.clone());
            let (tools, announced) = (tools.clone(), announced.clone());
            async move {
                let announce = || {
                    announced.fetch_add(1, Ordering::SeqCst);
                };
                tools.follow(&client, &store, announce).await
            }
        });
        Self {
            _dir: dir,
            store,
            tools,
            client,
            announced,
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

pub(super) fn pushed(fake: &Fake) -> Vec<(String, Value)> {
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
    let mut without = pushed(&fake).split_off(2);
    without.sort_by(|(one, _), (other, _)| one.cmp(other));
    let nothing = ["busy", "idle"].map(|thread| (thread.to_owned(), none()));
    assert_eq!(without, nothing);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_is_marked_while_t3_leaves_it_tools_it_lost_and_the_change_is_announced() {
    let mail = || json!({"mcpServers": {"mail": true}});
    let refusal = json!([{"_tag": "Fail", "error": {"message": BUSY}}]);
    let run = || json!("run-1");
    let threads = vec![
        row("idle", mail(), Value::Null),
        row("working", mail(), run()),
        row("gaining", mail(), run()),
        row("queue held", mail(), Value::Null),
    ];
    let fake = Fake::start(move |tag, command, id| match tag {
        SHELL => vec![chunk(id, vec![listed(threads.clone())])],
        _ if command["threadId"] == "queue held" => vec![fail(id, refusal.clone())],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let bound = ["idle", "working", "queue held"].map(|thread| (thread, "everyday"));
    let bound = [&bound[..], &[("gaining", "more")]].concat();
    let more: (&str, &[&str], &[&str]) = ("more", &[], &["mail", "wiki"]);
    let having = |servers| sets(None, &[("everyday", &[], servers), more]);
    let following = Following::start(&fake, &bound, Some(having(&["mail"]))).await;
    let marked = async |expected: &[&str], announced: usize| {
        until(format!("{expected:?} are marked"), || {
            let all = ["idle", "working", "gaining", "queue held"];
            let mut listed = all.map(|id| HostThread {
                root: "/repo".to_owned(),
                thread: thread_summary(&row(id, json!({}), Value::Null), None),
            });
            following.tools.mark(&mut listed);
            let marked = listed.iter().filter(|listed| listed.thread.reaches_lost);
            marked
                .map(|listed| listed.thread.id.as_str())
                .eq(expected.iter().copied())
                && following.announced.load(Ordering::SeqCst) == announced
        })
        .await;
    };
    marked(&[], 1).await;
    following.apply(having(&["wiki"]));
    marked(&["working", "queue held"], 2).await;
    let taken = json!({"mcpServers": {"wiki": true}});
    fake.push(SHELL, vec![updated(row("working", taken, Value::Null))]);
    marked(&["queue held"], 3).await;
    let sent = fake.payloads(COMMAND).len();
    fake.push(SHELL, vec![updated(holding("working", "mail"))]);
    fake.received(COMMAND, sent + 1).await;
    assert_eq!(
        told(&fake).split_off(sent),
        ["working"],
        "a refused one waits"
    );
}

fn carried(workspace: &str, set: Option<&str>) -> CarriedTools {
    CarriedTools {
        assumed: false,
        workspace: workspace.to_owned(),
        given: false,
        set: set.map(str::to_owned),
        changes: ToolChanges::default(),
        ceilings: Ceilings::default(),
    }
}

pub(super) fn bring(store: &Store, workspace: &str, set: Option<&str>, limited: &[&str]) {
    let mut ceilings = Ceilings::default();
    for server in limited {
        ceilings.record(&store.offered().unwrap().servers.identity(server));
    }
    let carried = CarriedTools {
        ceilings,
        ..carried(workspace, set)
    };
    store.arrive("moved", 1, carried, true).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_keeps_its_own_tools_in_t3_while_an_adoption_is_decided_and_after_its_refusal() {
    let own = json!({"mcpServers": {"own": true, "wiki": true}});
    let fake = Fake::start(answering(vec![
        row("moved", own.clone(), Value::Null),
        emptied("other"),
    ]))
    .await;
    let following = Following::start(&fake, &[], Some(sets(None, BOTH))).await;
    fake.received(SHELL, 1).await;
    let store = &following.store;
    let refuse = || thread_sets::empty_copy(&store.db(), "moved").unwrap();
    let recorded = |thread: &str| -> bool {
        let sql = "SELECT EXISTS (SELECT 1 FROM thread_set WHERE thread = ?1)";
        let recorded = store.db().query_row(sql, [thread], |row| row.get(0));
        recorded.unwrap()
    };
    let mut sent = Vec::new();
    let mut turns = [("everyday", "mail"), ("hiring", "wiki")].iter().cycle();
    let mut told = async |moved: Option<Value>| {
        let (set, server) = turns.next().unwrap();
        thread_sets::set(&store.db(), "other", Some(&to(set))).unwrap();
        following.tools.wake();
        sent.extend(moved.map(|servers| ("moved".to_owned(), servers)));
        sent.push(("other".to_owned(), json!({*server: true})));
        fake.received(COMMAND, sent.len()).await;
        assert_eq!(pushed(&fake), sent);
    };
    let north = north().workspace;
    for set in [Some("hiring"), None, Some("gone")] {
        bring(store, &north, set, &[]);
        told(None).await;
        let (offered, bound) = store.offered_to("moved").unwrap();
        let shown = offered.shown(bound.as_ref(), &thread_sets::from_t3(&own));
        let shown = shown.unwrap();
        assert_eq!((shown.set, shown.pending), (ThreadSet::Custom, false));
        thread_sets::copy(&store.db(), "moved", "branch").unwrap();
        refuse();
        told(None).await;
        assert_eq!(["moved", "branch"].map(recorded), [false; 2], "{set:?}");
    }

    bring(store, &north, Some("hiring"), &["wiki"]);
    told(Some(json!({"own": true}))).await;
    refuse();
    bring(store, "elsewhere", Some("hiring"), &["wiki"]);
    refuse();
    told(None).await;
    thread_sets::copy(&store.db(), "moved", "branch").unwrap();
    for thread in ["moved", "branch"] {
        let choice = SetChoice::Id("hiring".to_owned());
        let bound = store.rebind(thread, |offered, earlier| {
            Ok(offered.switched(earlier, &choice, ToolChanges::default(), &BTreeMap::new()))
        });
        let tools = store.offered().unwrap().tools(&bound.unwrap().unwrap());
        assert!(
            !tools.servers.contains_key("wiki"),
            "{thread} keeps the limit"
        );
    }
}

#[test]
fn a_set_only_given_by_an_earlier_host_makes_way_for_the_one_the_thread_had() {
    let (_dir, store) = opened();
    apply(&store, &sets(Some("everyday"), BOTH));
    let arrives = |set: &str, given: bool| {
        let workspace = store.follows().unwrap().unwrap().workspace;
        let carried = CarriedTools {
            given,
            ..carried(&workspace, Some(set))
        };
        let bound = store.arrive("moved", 1, carried, false).unwrap();
        (bound.unwrap().set.unwrap(), given_only(&store))
    };
    assert_eq!(arrives("everyday", true), ("everyday".to_owned(), true));
    assert_eq!(arrives("hiring", false), ("hiring".to_owned(), false));
    assert_eq!(arrives("everyday", true), ("hiring".to_owned(), false));
    let counted = thread_sets::counted(&store.db(), &Default::default()).unwrap();
    assert!(counted.is_empty(), "only listed threads count");
}

fn given_only(store: &Store) -> bool {
    thread_sets::only_given(&store.db(), "moved").unwrap()
}

#[test]
fn a_refused_adoption_leaves_the_set_the_host_had_given_the_thread() {
    let (_dir, store) = opened();
    let sets = sets(Some("everyday"), BOTH);
    apply(&store, &sets);
    thread_sets::bind_existing(&mut store.db(), &sets, ["moved"].into_iter()).unwrap();
    let bound = || thread_sets::bound(&store.db(), "moved").unwrap();
    for _ in 0..2 {
        bring(&store, &north().workspace, Some("hiring"), &["mail"]);
        assert_eq!(bound(), None);
        thread_sets::empty_copy(&store.db(), "moved").unwrap();
        let given = bound().expect("the set the host gave");
        assert_eq!(given.set.as_deref(), Some("everyday"));
        assert!(
            !given.ceilings.is_empty(),
            "what the move brought still limits it"
        );
    }
    bring(&store, &north().workspace, Some("hiring"), &[]);
    thread_sets::keep_copy(&store.db(), "moved").unwrap();
    assert_eq!(bound().unwrap().set.as_deref(), Some("hiring"));
    let again = carried(&north().workspace, Some("everyday"));
    store.arrive("moved", 1, again, false).unwrap();
    assert_eq!(
        bound().unwrap().set.as_deref(),
        Some("hiring"),
        "its own by now"
    );
}

#[test]
fn a_host_without_sets_holds_limits_only_while_its_threads_get_nothing_from_it() {
    let skill = |folder: &str| {
        let files = [("SKILL.md".to_owned(), format!("---\nname: {folder}\n---\n"))];
        [(folder.to_owned(), files.into())].into()
    };
    let holds = |sets: Option<Sets>, skills, servers: &[&str]| {
        let blocks = Blocks {
            skills,
            ..Default::default()
        };
        let managed = Managed {
            servers: servers
                .iter()
                .map(|name| ((*name).to_owned(), String::new()))
                .collect(),
            ..Default::default()
        };
        Offered::of(sets, &blocks, managed, Ceilings::default()).holds_limits()
    };
    assert!(holds(None, Default::default(), &[]));
    assert!(!holds(None, Default::default(), &["mail"]));
    assert!(!holds(None, skill("draw"), &[]), "its Skills are on");
    assert!(holds(None, skill("liquid-apps"), &[]), "on everywhere");
    assert!(holds(Some(sets(None, &[])), skill("draw"), &["mail"]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_refused_while_the_sets_are_read_reaches_no_thread() {
    for before in 0.. {
        let threads = vec![emptied("moved")];
        let fake = Fake::start(answering(threads)).await;
        let (_dir, store) = opened();
        apply(&store, &sets(None, &[("hiring", &[], &["wiki"])]));
        bring(&store, &north().workspace, Some("hiring"), &[]);
        let reads = Arc::new(AtomicUsize::new(0));
        let read = reads.clone();
        *store.meanwhile.lock().unwrap() = Some(Box::new(move |db| {
            if read.fetch_add(1, Ordering::SeqCst) == before {
                thread_sets::empty_copy(db, "moved").unwrap();
            }
        }));
        let (threads, client) = (ThreadSets::default(), fake.client().await);
        threads.settle(&client, &store).await.unwrap();
        assert_eq!(pushed(&fake), [], "refused before read {before}");
        if reads.load(Ordering::SeqCst) <= before {
            assert!(before > 0, "no refusal came");
            break;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_t3_removes_loses_its_set_but_an_archived_one_and_an_agents_own_keep_theirs() {
    let threads = ["gone", "archived", "own", "last", "listed"];
    let rows = threads.map(|thread| row(thread, json!({}), Value::Null));
    let [first, failing] = [(); 2].map(|()| std::sync::atomic::AtomicBool::new(true));
    let once = |flag: &std::sync::atomic::AtomicBool| {
        flag.swap(false, std::sync::atomic::Ordering::SeqCst)
    };
    let fake = Fake::start(move |tag, _, id| match tag {
        SHELL if once(&first) => vec![chunk(id, vec![listed(rows.to_vec())])],
        SHELL => vec![chunk(id, vec![listed(vec![rows[4].clone()])])],
        "orchestration.getArchivedShellSnapshot" if once(&failing) => {
            let refusal = json!([{"_tag": "Fail", "error": {"message": "Later."}}]);
            vec![fail(id, refusal)]
        }
        "orchestration.getArchivedShellSnapshot" => {
            vec![ok(id, json!({"threads": [rows[1].clone()]}))]
        }
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let bound = threads.map(|thread| (thread, "everyday"));
    let following = Following::start(&fake, &bound, None).await;
    let new = super::agents::new_agent(crate::Permissions::Auto);
    crate::agents::create(&following.store.db(), &following._dir, &new, "own").unwrap();
    fake.received(SHELL, 1).await;
    fake.push(
        SHELL,
        ["gone", "archived", "own", "last"]
            .map(|thread| json!({"kind": "thread.removed", "location": "active", "threadId": thread}))
            .to_vec(),
    );
    let kept = || thread_sets::all(&following.store.db()).unwrap();
    until("the last removal is handled".to_owned(), || {
        !kept().contains_key("last")
    })
    .await;
    let kept: Vec<_> = kept().into_keys().collect();
    assert_eq!(kept, ["archived", "listed", "own"]);
}

#[test]
fn a_renamed_entry_keeps_a_threads_own_change_and_a_removed_one_drops_it() {
    let (_dir, store) = opened();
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
        ..Binding::default()
    };
    thread_sets::set(&store.db(), "thread-1", Some(&own)).unwrap();
    let own_now = || {
        let bound = thread_sets::bound(&store.db(), "thread-1").unwrap();
        bound.unwrap().changes
    };

    apply(
        &store,
        &named(&[("post", "m1"), ("mail", "w1")], &[("audit", "r1")]),
    );
    assert_eq!(
        own_now(),
        changes(
            &[("audit", false), ("repo-skill", true)],
            &[("post", false), ("mail", true)]
        )
    );
    apply(&store, &named(&[("post", "m1")], &[]));
    assert_eq!(
        own_now(),
        changes(&[("repo-skill", true)], &[("post", false)])
    );
}

#[test]
fn a_host_that_changes_its_workspace_keeps_a_threads_own_change_to_what_stays_on_it() {
    let (_dir, store) = opened();
    let apply = |workspace: &str, ids: &[(&str, &str)], gone: &[Block]| {
        let follows = Follows {
            workspace: workspace.to_owned(),
            name: workspace.to_owned(),
        };
        store.follow(&follows).unwrap();
        let server = |name: &str| match command_server(name, "run", &[]) {
            Change::McpServer { name, server } => server.map(|server| (name, server)),
            _ => None,
        };
        let servers = ids.iter();
        let blocks = Blocks {
            mcp_servers: servers.filter_map(|(name, _)| server(name)).collect(),
            ..Blocks::default()
        };
        let ids = ids.iter();
        let sets = Sets {
            server_ids: ids
                .map(|(name, id)| ((*name).to_owned(), (*id).to_owned()))
                .collect(),
            sent: Some(Sent {
                workspace: workspace.to_owned(),
                blocks: Vec::new(),
                own: Vec::new(),
            }),
            ..Sets::default()
        };
        let written = store.apply(&follows, &blocks, Some(&sets), [gone, &[]], |_| Ok(()));
        written.unwrap();
        let bound = thread_sets::bound(&store.db(), "thread-1").unwrap();
        bound.map(|bound| bound.changes)
    };
    apply(
        "first",
        &[("mail", "m1"), ("wiki", "w1"), ("gone", "g1")],
        &[],
    );
    let own = Binding {
        set: None,
        changes: changes(&[], &[("mail", false), ("wiki", true), ("gone", true)]),
        ..Binding::default()
    };
    thread_sets::set(&store.db(), "thread-1", Some(&own)).unwrap();
    let gone = Block {
        kind: BlockKind::McpServer,
        name: "gone".to_owned(),
    };
    let kept = apply("second", &[("mail", "m1")], &[gone]);
    let stays = changes(&[], &[("mail", false), ("wiki", true)]);
    assert_eq!(kept, Some(stays));
    apply("second", &[], &[]);
    let replaced = apply("second", &[("mail", "m3")], &[]);
    assert_eq!(replaced, Some(changes(&[], &[("wiki", true)])));

    let (_dir, store) = opened();
    let north = [("mail", "m1", "mail"), ("post", "p1", "post")];
    Studio::of("north", &north).apply(&store, &[]);
    choose(&store, None, &[("mail", false), ("post", true)]);
    Studio::of("north", &[north[0]]).apply(&store, &[]);
    Studio::of("south", &[("post", "m1", "mail")]).apply(&store, &[]);
    let on = chosen(&store).changes.servers["post"];
    assert!(!on, "off follows the server the host holds");
}

#[test]
fn a_workspace_decides_what_a_set_gives_but_cannot_lift_a_threads_own_switch_off() {
    let servers = [("mail", "m1", "gh"), ("wiki", "w1", "wiki")];
    let north = Studio::of("north", &servers).set("s1", &["wiki"]);
    let south = Studio::of("south", &servers).set("s1", &["mail", "wiki"]);
    let (_dir, store) = north.chosen();
    turn(&store, "wiki", false);
    south.apply(&store, &[]);
    assert_eq!(given(&store, "mail"), Some(true));
    assert_eq!(given(&store, "wiki"), None);
    switch(&store, Some("s1"), BTreeMap::new(), &[]);
    assert_eq!(given(&store, "wiki"), None);
    turn(&store, "wiki", true);
    north.apply(&store, &[]);
    assert_eq!(given(&store, "mail"), None);
    assert_eq!(given(&store, "wiki"), Some(true));
}

#[test]
fn an_own_on_for_the_hosts_version_ends_with_it_and_follows_no_rename() {
    let south = |name, run| Studio::of("south", &[(name, "m1", run)]);
    let theirs = || Studio::of("north", &[("mail", "m1", "theirs")]);
    let (_dir, store) = opened();
    theirs().apply(&store, &[]);
    south("mail", "ours").apply(&store, &[]);
    choose(&store, None, &[("mail", true)]);
    south("post", "ours").apply(&store, &[]);
    assert_eq!(given(&store, "post"), None);

    let (_dir, store) = opened();
    theirs().apply(&store, &[]);
    choose(&store, None, &[("mail", true)]);
    south("mail", "ours").apply(&store, &[]);
    south("mail", "newer").apply(&store, &[]);
    south("mail", "newer").apply(&store, &[block("mail")]);
    assert!(chosen(&store).changes.servers.is_empty(), "replaced");
}

#[derive(Clone, Default)]
struct Studio {
    name: &'static str,
    servers: BTreeMap<&'static str, (String, String)>,
    sets: Vec<CapabilitySet>,
}

impl Studio {
    fn chosen(&self) -> (Dir, Store) {
        let (dir, store) = opened();
        self.apply(&store, &[]);
        choose(&store, Some("s1"), &[]);
        (dir, store)
    }

    fn of(name: &'static str, servers: &[(&'static str, &str, &str)]) -> Self {
        let servers = servers.iter();
        Self {
            name,
            servers: servers
                .map(|(name, id, run)| (*name, ((*id).to_owned(), (*run).to_owned())))
                .collect(),
            sets: Vec::new(),
        }
    }

    fn set(mut self, id: &str, servers: &[&str]) -> Self {
        let named = servers.iter().map(|name| (*name).to_owned());
        self.sets.push(CapabilitySet {
            id: id.to_owned(),
            name: id.to_owned(),
            servers: named.collect(),
            ..CapabilitySet::default()
        });
        self
    }

    fn apply(&self, store: &Store, overwrite: &[Block]) {
        self.try_apply(store, overwrite).unwrap();
    }

    fn try_apply(&self, store: &Store, overwrite: &[Block]) -> Result<(), String> {
        let follows = Follows {
            workspace: self.name.to_owned(),
            name: self.name.to_owned(),
        };
        store.follow(&follows).unwrap();
        let servers = self.servers.iter();
        let server =
            |(name, (_, run)): (&&str, &(String, String))| ((*name).to_owned(), running(run));
        let blocks = Blocks {
            mcp_servers: servers.clone().map(server).collect(),
            ..Blocks::default()
        };
        let sets = Sets {
            sets: self.sets.clone(),
            server_ids: servers
                .map(|(name, (id, _))| ((*name).to_owned(), id.clone()))
                .collect(),
            sent: Some(Sent {
                workspace: self.name.to_owned(),
                blocks: Vec::new(),
                own: Vec::new(),
            }),
            ..Sets::default()
        };
        store.apply(&follows, &blocks, Some(&sets), [overwrite, &[]], |_| Ok(()))?;
        let held = store.current().unwrap().blocks.mcp_servers;
        let placed = Managed {
            servers: held
                .into_iter()
                .map(|(name, server)| (name, intended(&server)))
                .collect(),
            ..Managed::default()
        };
        store.hold(&placed)
    }
}

fn running(run: &str) -> McpServer {
    match command_server("any", run, &[]) {
        Change::McpServer { server, .. } => server.unwrap(),
        _ => panic!("an MCP server"),
    }
}

fn block(name: &str) -> Block {
    Block {
        kind: BlockKind::McpServer,
        name: name.to_owned(),
    }
}

const THREAD: &str = "thread-1";

fn choose(store: &Store, set: Option<&str>, servers: &[(&str, bool)]) {
    let binding = Binding {
        set: set.map(str::to_owned),
        changes: changes(&[], servers),
        ..Binding::default()
    };
    thread_sets::set(&store.db(), THREAD, Some(&binding)).unwrap();
}

fn chosen(store: &Store) -> Binding {
    let bound = thread_sets::bound(&store.db(), THREAD).unwrap();
    bound.unwrap()
}

fn given(store: &Store, server: &str) -> Option<bool> {
    store
        .offered()
        .unwrap()
        .tools(&chosen(store))
        .servers
        .get(server)
        .copied()
}

fn own_shown(store: &Store) -> BTreeMap<String, bool> {
    let shown = store
        .offered()
        .unwrap()
        .shown(Some(&chosen(store)), &ToolChanges::default());
    shown.unwrap().changes.servers
}

fn switch(
    store: &Store,
    set: Option<&str>,
    servers: BTreeMap<String, bool>,
    turned: &[(&str, bool)],
) {
    let choice = set.map_or(SetChoice::None, |set| SetChoice::Id(set.to_owned()));
    let changes = ToolChanges {
        servers,
        ..ToolChanges::default()
    };
    let turned = turned
        .iter()
        .map(|(name, on)| ((*name).to_owned(), *on))
        .collect();
    store
        .rebind(THREAD, |offered, earlier| {
            Ok(offered.switched(earlier, &choice, changes, &turned))
        })
        .unwrap();
}

fn turn(store: &Store, server: &str, on: bool) {
    let set = chosen(store).set;
    let offered = store.offered().unwrap();
    let named = offered
        .set(&chosen(store))
        .is_some_and(|set| set.servers.contains(server));
    let mut servers = own_shown(store);
    servers.remove(server);
    servers.extend((named != on).then(|| (server.to_owned(), on)));
    switch(store, set.as_deref(), servers, &[(server, on)]);
}

#[test]
fn a_threads_switch_off_outlives_its_set_its_name_its_id_and_any_number_of_moves() {
    let mail = |workspace, name, id, run| Studio::of(workspace, &[(name, id, run)]);
    let north = mail("north", "mail", "m1", "gh").set("s1", &["mail"]);
    let all = |studio: Studio, name| studio.set("s1", &[name]);
    let empty = Studio::of("south", &[]);
    let same_run = all(mail("south", "post", "x1", "gh"), "post");
    for (moves, server) in [
        (vec![same_run.clone()], "post"),
        (
            vec![empty, all(mail("west", "mail", "m1", "gh"), "mail")],
            "mail",
        ),
        (
            vec![same_run, all(mail("west", "news", "x1", "other"), "news")],
            "news",
        ),
    ] {
        let (_dir, store) = opened();
        north.apply(&store, &[]);
        choose(&store, Some("s1"), &[("mail", false)]);
        for studio in &moves {
            studio.apply(&store, &[]);
        }
        assert_eq!(given(&store, server), None, "{server}");
        assert_eq!(own_shown(&store), changes(&[], &[(server, false)]).servers);
        north.apply(&store, &[]);
        assert_eq!(given(&store, "mail"), None, "at home again");
        moves.last().unwrap().apply(&store, &[]);
        turn(&store, server, true);
        assert_eq!(given(&store, server), Some(true));
    }
}

#[test]
fn a_copied_and_a_carried_thread_keep_their_own_switch_off() {
    let mail = |workspace| Studio::of(workspace, &[("mail", "m1", "gh")]).set("s1", &["mail"]);
    let (_dir, store) = mail("north").chosen();
    turn(&store, "mail", false);
    let south = mail("south");
    south.apply(&store, &[]);
    let of = |store: &Store, thread: &str| {
        let bound = thread_sets::bound(&store.db(), thread).unwrap().unwrap();
        store
            .offered()
            .unwrap()
            .tools(&bound)
            .servers
            .get("mail")
            .copied()
    };
    thread_sets::copy(&store.db(), THREAD, "copy").unwrap();
    assert_eq!(of(&store, "copy"), None);

    let carried = |set: &str| {
        let bound = chosen(&store);
        CarriedTools {
            changes: bound.changes,
            ceilings: bound.ceilings,
            ..carried("south", Some(set))
        }
    };
    let (_other, there) = opened();
    south.apply(&there, &[]);
    let offered = there.offered().unwrap();
    let on = |set: &str| Binding {
        set: Some(set.to_owned()),
        ..Binding::default()
    };
    thread_sets::set(&there.db(), "back", Some(&on("s1"))).unwrap();
    for (thread, set) in [("new", "s1"), ("gone", "s9"), ("back", "s1")] {
        let arrived = carried(set);
        thread_sets::arrive(&there.db(), &offered, Some("south"), thread, 1, arrived).unwrap();
        let mut bound = thread_sets::bound(&there.db(), thread).unwrap().unwrap();
        bound.set = Some("s1".to_owned());
        assert_eq!(
            offered.tools(&bound).servers.get("mail").copied(),
            None,
            "{thread}"
        );
    }
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % sides as u64).unwrap()
    }

    fn one<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.roll(of.len())]
    }

    fn studio(&mut self, name: &'static str) -> Studio {
        let mut ids: Vec<String> = (1..=12).map(|id: u8| id.to_string()).collect();
        let mut studio = Studio::of(name, &[]);
        for server in SERVERS {
            if self.roll(4) > 0 {
                let id = ids.remove(self.roll(ids.len()));
                let run = format!("run-{}", self.roll(12));
                studio.servers.insert(server, (id, run));
            }
        }
        for set in ["s1", "s2"] {
            if self.roll(4) > 0 {
                let named = SERVERS.into_iter().filter(|_| self.roll(3) > 0);
                studio = studio.set(set, &named.collect::<Vec<_>>());
            }
        }
        studio
    }
}

const SERVERS: [&str; 4] = ["mail", "wiki", "post", "news"];

type Servers = BTreeMap<String, McpServer>;

fn held(store: &Store) -> Servers {
    store.current().unwrap().blocks.mcp_servers
}

fn placed(store: &Store, workspace: &str) -> Servers {
    let placed = crate::config::desired::baseline(&store.db(), workspace);
    placed.unwrap().mcp_servers
}

fn reaches(store: &Store) -> BTreeMap<&'static str, McpServer> {
    let (held, bound, offered) = (held(store), chosen(store), store.offered().unwrap());
    let tools = offered.tools(&bound);
    let reach = |server| {
        tools.servers.get(server)?;
        Some((server, held[server].clone()))
    };
    SERVERS.into_iter().filter_map(reach).collect()
}

#[derive(Clone, PartialEq, Debug)]
struct Seen {
    server: [Option<String>; 3],
    fixed: bool,
}

impl Seen {
    fn meets(&self, server: &[Option<String>; 3]) -> bool {
        let mut both = self.server.iter().zip(server);
        both.any(|(seen, now)| seen.is_some() && seen == now)
    }
}

#[derive(Default)]
struct History(Vec<Seen>);

impl History {
    fn servers(store: &Store) -> BTreeMap<&'static str, [Option<String>; 3]> {
        let current = store.current().unwrap();
        let ids = current.sets.unwrap().server_ids;
        let server = |name: &'static str| {
            let run = current.blocks.mcp_servers.get(name);
            let run = run.map(|run| format!("{run:?}"));
            (name, [ids.get(name).cloned(), Some(name.to_owned()), run])
        };
        SERVERS.map(server).into()
    }

    fn follow(&mut self, store: &Store) {
        let mut servers: Vec<_> = Self::servers(store).into_values().collect();
        servers.retain(|[id, _, run]| id.is_some() || run.is_some());
        let mut open = std::mem::take(&mut self.0);
        let mut known = std::collections::BTreeSet::new();
        while let Some(seen) = open.pop() {
            if !known.insert(format!("{seen:?}")) {
                continue;
            }
            for server in servers.iter().filter(|server| seen.meets(server)) {
                open.push(Seen {
                    server: server.clone(),
                    ..seen.clone()
                });
            }
            self.0.push(seen);
        }
    }

    fn note(&mut self, store: &Store) {
        let bound = chosen(store);
        for (name, server) in Self::servers(store) {
            if bound.changes.servers.get(name) == Some(&false) {
                self.0.push(Seen {
                    server,
                    fixed: false,
                });
            }
        }
        self.follow(store);
    }

    fn turn_on(&mut self, server: &[Option<String>; 3]) {
        for seen in &mut self.0 {
            let [id, name, run] = &mut seen.server;
            let is = |a: &Option<String>, b: &Option<String>| a.is_some() && a == b;
            if is(id, &server[0]) || is(run, &server[2]) {
                (*id, *run) = (None, None);
                *name = None;
            } else if is(name, &server[1]) {
                *name = None;
            }
        }
        self.0
            .retain(|seen| seen.server.iter().any(Option::is_some));
    }

    fn check(&self, store: &Store, why: &str) -> usize {
        let bound = chosen(store);
        let offered = store.offered().unwrap();
        let set = offered.set(&bound);
        let (reached, held) = (reaches(store), held(store));
        let servers = Self::servers(store);
        for name in set.into_iter().flat_map(|set| &set.servers) {
            let server = &servers[name.as_str()];
            let fits = !self.0.iter().any(|seen| seen.fixed && seen.meets(server));
            let off = bound.changes.servers.get(name) == Some(&false);
            let on = fits && !off && held.contains_key(name);
            assert_eq!(
                reached.contains_key(name.as_str()),
                on,
                "{why}: {name} of {server:?}"
            );
        }
        let every = changes(&[], &SERVERS.map(|name| (name, true)));
        let unknown = offered.unknown(&every).servers;
        for (name, server) in &servers {
            let mut bounds = self.0.iter().filter(|seen| seen.fixed);
            let off = !unknown.contains_key(*name);
            let bound = bounds.any(|seen| seen.meets(server));
            assert!(off || !bound, "{why}: an unknown thread has {name}");
        }
        for name in reached.keys() {
            let server = &servers[*name];
            let by_set = set.is_some_and(|set| set.servers.contains(*name));
            for seen in self.0.iter().filter(|seen| seen.meets(server)) {
                let bounds = seen.fixed || !by_set;
                assert!(!bounds, "{why}: {name} of {server:?} is past {seen:?}");
            }
        }
        reached.len()
    }
}

fn followed([here, there]: [&Studio; 2], had: &Servers, server: &str, run: &McpServer) -> bool {
    let Some((id, _)) = there.servers.get(server) else {
        return false;
    };
    let mut servers = here.servers.iter();
    servers.any(|(name, (known, placed))| {
        known == id
            && had.get(*name).map_or(here.name == there.name, |was| {
                *was == running(placed) || was == run
            })
    })
}

#[test]
fn a_thread_keeps_its_switches_across_set_edits_overwrites_and_moves() {
    let steps = 300;
    let store = Store::open(std::path::Path::new(":memory:")).unwrap();
    let mut dice = Dice(0x9e37_79b9_7f4a_7c15);
    let mut history = History::default();
    let mut studios: BTreeMap<&str, Studio> = ["north", "south", "west"]
        .map(|name| (name, dice.studio(name)))
        .into();
    let mut here = studios["north"].clone();
    here.apply(&store, &[]);
    choose(&store, Some("s1"), &[]);
    let (mut kept, mut turned) = (0, 0);
    for step in 0..steps {
        history.note(&store);
        let event = dice.roll(6);
        if event == 0 {
            let set = dice.one(&[None, Some("s1"), Some("s2"), Some("gone")]);
            switch(&store, set, BTreeMap::new(), &[]);
            history.check(&store, &format!("{step}: picked {set:?}"));
            continue;
        }
        if event < 3 {
            let (server, on) = (dice.one(&SERVERS), dice.roll(3) > 0);
            turn(&store, server, on);
            if on {
                history.turn_on(&History::servers(&store)[server]);
            }
            let reached = given(&store, server).is_some();
            assert_eq!(
                reached,
                on && held(&store).contains_key(server),
                "{step}: {server}"
            );
            turned += usize::from(reached);
            history.check(&store, &format!("{step}: turned {server} {on}"));
            continue;
        }
        let next = if event == 3 {
            here.name
        } else {
            dice.one(&["north", "south", "west"])
        };
        if dice.roll(2) == 0 {
            studios.insert(next, dice.studio(next));
        }
        let there = studios[next].clone();
        let overwrite = SERVERS.map(block)[dice.roll(5)..].to_vec();
        let mut free = here.clone();
        let ids = store.current().unwrap().sets.unwrap().server_ids;
        let mut remove = Vec::new();
        for (name, (id, _)) in &there.servers {
            if ids.get(*name).is_some_and(|was| was != id) {
                free.servers.remove(name);
                remove.push(block(name));
            }
        }
        let transfer = !remove.is_empty();
        if transfer {
            let before = (held(&store), reaches(&store), chosen(&store));
            let error = there.try_apply(&store, &overwrite).unwrap_err();
            assert!(error.contains("two steps"));
            assert_eq!((held(&store), reaches(&store), chosen(&store)), before);
        }
        let first = transfer.then_some((free, remove));
        for (there, overwrite) in first.into_iter().chain([(there, overwrite)]) {
            let next = there.name;
            let (before, had, was) = (reaches(&store), held(&store), placed(&store, here.name));
            let servers = History::servers(&store);
            there.apply(&store, &overwrite);
            let has = held(&store);
            history.follow(&store);
            let now = History::servers(&store);
            for (name, server) in &servers {
                let replaced = had.get(*name) != was.get(*name) && had.get(*name) != has.get(*name);
                let now = &now[name];
                for seen in &mut history.0 {
                    let same = replaced && (seen.meets(server) || seen.meets(now));
                    seen.fixed |= next != here.name || same;
                }
            }
            let why = format!("{step}: {} to {next}, overwriting {overwrite:?}", here.name);
            kept += history.check(&store, &why);
            let by_set = store.offered().unwrap().set(&chosen(&store)).cloned();
            let by_set = by_set.map(|set| set.servers).unwrap_or_default();
            for (server, run) in reaches(&store) {
                let stayed = had.get(server) == Some(&run) && before.contains_key(server);
                let followed = followed([&here, &there], &had, server, &run);
                assert!(
                    by_set.contains(server) || stayed || followed,
                    "{why}: {server} {run:?}"
                );
            }
            here = there;
            history.note(&store);
        }
    }
    assert!(kept > steps / 30, "{kept} servers stayed on");
    assert!(turned > steps / 8, "{turned} servers were turned on");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_waits_until_t3_holds_what_it_shows_whatever_t3_was_told_before() {
    let answer = |tag: &str, _: &Value, id: &str| match tag {
        SHELL => {
            let idle = row(THREAD, json!({}), Value::Null);
            vec![chunk(id, vec![at(1, listed(vec![idle]))])]
        }
        _ => Vec::new(),
    };
    let (fake, thread) = follow_answering(projection(json!({})), 1, answer).await;
    let (_dir, store) = opened();
    apply(&store, &sets(None, &[("everyday", &[], &["mail"])]));
    choose(&store, Some("everyday"), &[]);
    let threads = ThreadSets::default();
    let waits = |set: Option<&str>| {
        choose(&store, set, &[]);
        let shown = threads.shown(&store, &thread).unwrap().unwrap();
        let named = set.map_or(ThreadSet::None, |set| ThreadSet::Id(set.to_owned()));
        assert_eq!(shown.set, named);
        shown.pending
    };
    let takes = async |set, before: Option<&str>, sequence: u64| {
        assert!(waits(set));
        let settled = threads.settle(&thread.client, &store);
        let taken = async {
            fake.received(COMMAND, sequence as usize - 1).await;
            assert!(waits(before), "T3 may take the tools of the other set");
            assert!(waits(set));
            let id = fake.request_id(COMMAND);
            fake.answer(ok(&id, json!({"sequence": sequence})));
        };
        let (settled, ()) = tokio::join!(settled, taken);
        settled.unwrap();
        assert!(waits(before), "T3 took them, the thread did not hear of it");
        assert!(!waits(set));
    };
    takes(Some("everyday"), None, 2).await;
    takes(None, Some("everyday"), 3).await;
    let told = fake.payloads(COMMAND);
    for (sequence, last) in [(2, 0), (3, 1), (4, 0)] {
        let taken = json!({"id": THREAD, "toolOverrides": told[last]["toolOverrides"]});
        fake.send_events(vec![event(sequence, "thread.updated", taken)]);
        until("the thread hears of its tools".to_owned(), || {
            thread.applied() == sequence
        })
        .await;
        assert_eq!(waits(None), sequence == 4);
        assert_eq!(waits(Some("everyday")), sequence < 4);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn t3_is_never_told_the_tools_of_a_set_the_thread_no_longer_has() {
    let idle = ["first", "second"].map(|thread| row(thread, json!({}), Value::Null));
    let fake = Fake::start(move |tag, _, id| match tag {
        SHELL => vec![chunk(id, vec![listed(idle.to_vec())])],
        _ => Vec::new(),
    })
    .await;
    let (_dir, store) = opened();
    apply(&store, &sets(None, &[("everyday", &[], &["mail"])]));
    let bind = |thread, bound| thread_sets::set(&store.db(), thread, Some(&bound)).unwrap();
    bind("first", to("everyday"));
    bind("second", to("everyday"));
    let (threads, client) = (ThreadSets::default(), fake.client().await);
    let settled = threads.settle(&client, &store);
    let switched = async {
        fake.received(COMMAND, 1).await;
        bind("second", Binding::default());
        for told in 1..=2 {
            fake.received(COMMAND, told).await;
            fake.answer(ok(&fake.request_id(COMMAND), json!({})));
        }
    };
    let within = Duration::from_secs(30);
    let both = tokio::time::timeout(within, async { tokio::join!(settled, switched) });
    let (settled, ()) = both.await.expect("nothing more is told");
    settled.unwrap();
    let told = pushed(&fake);
    assert_eq!(told[0], ("first".to_owned(), json!({"mail": true})));
    assert_eq!(told.len(), 2);
    assert!(told[1].1["mail"].is_null(), "{:?}", told[1]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_switch_uses_one_state_of_the_host_whenever_the_host_moves_meanwhile() {
    let (_dir, store) = opened();
    let state = |workspace, servers: &[&str]| {
        let studio = Studio::of(workspace, &[("mail", "m1", "gh")]);
        studio.set("s1", servers).apply(&store, &[]);
        let db = store.db();
        let bound = thread_sets::bound(&db, THREAD).unwrap();
        (load_sets(&db).unwrap().unwrap(), bound)
    };
    state("north", &[]);
    choose(&store, Some("s1"), &[("mail", false)]);
    let north = state("north", &[]);
    let south = state("south", &["mail"]);
    assert_ne!(north.1, south.1, "the move holds the switch-off");
    let put = |db: &Connection, (sets, bound): &(Sets, Option<Binding>)| {
        save_sets(db, sets).unwrap();
        thread_sets::set(db, THREAD, bound.as_ref()).unwrap();
    };
    let answer = |_: &str, _: &Value, id: &str| vec![ok(id, json!({}))];
    let (fake, thread) = follow_answering(projection(json!({})), 1, answer).await;
    let (threads, set) = (ThreadSets::default(), SetChoice::Id("s1".to_owned()));
    let turned = [("mail".to_owned(), true)].into();
    let mut refused = 0;
    for before in 0.. {
        put(&store.db(), &north);
        let (south, reads) = (south.clone(), Arc::new(AtomicUsize::new(0)));
        let read = reads.clone();
        *store.meanwhile.lock().unwrap() = Some(Box::new(move |db| {
            if read.fetch_add(1, Ordering::SeqCst) == before {
                put(db, &south);
            }
        }));
        let switched = threads.switch(&store, &thread, &set, ToolChanges::default(), &turned);
        let switched = switched.await;
        *store.meanwhile.lock().unwrap() = None;
        if reads.load(Ordering::SeqCst) <= before {
            break;
        }
        let sent = fake.payloads(COMMAND).pop().unwrap();
        let of_south = sent["toolOverrides"]["mcpServers"]["mail"] == true;
        assert_eq!(switched.is_ok(), of_south, "moved before read {before}");
        refused += usize::from(!of_south);
    }
    assert!(refused > 0, "no move came after the first read");
}

#[test]
fn a_thread_arrives_in_one_state_of_the_host_whenever_the_host_moves_meanwhile() {
    let state = |workspace| {
        let studio = Studio::of(workspace, &[("mail", "m1", "gh")]);
        studio.set("s1", &["mail"])
    };
    let arrived = |moves_before: usize| {
        let (_dir, store) = opened();
        let store = Arc::new(store);
        state("north").apply(&store, &[]);
        let (moved, reads) = (Dir::new(), Arc::new(AtomicUsize::new(0)));
        let south = Store::open(&moved.join("south.sqlite")).unwrap();
        state("south").apply(&south, &[]);
        let sets = load_sets(&south.db()).unwrap().unwrap();
        let (follows, read) = (south.follows().unwrap().unwrap(), reads.clone());
        *store.meanwhile.lock().unwrap() = Some(Box::new(move |db| {
            if read.fetch_add(1, Ordering::SeqCst) == moves_before {
                save_sets(db, &sets).unwrap();
                crate::config::desired::follow(db, &follows).unwrap();
            }
        }));
        let carried = CarriedTools {
            changes: changes(&[], &[("mail", true)]),
            ..carried("north", Some("s1"))
        };
        let bound = store.arrive(THREAD, 1, carried, false).unwrap();
        *store.meanwhile.lock().unwrap() = None;
        (reads.load(Ordering::SeqCst), bound)
    };
    let (_, on_south) = arrived(0);
    assert_eq!(on_south.as_ref().and_then(|bound| bound.set.clone()), None);
    for before in 1.. {
        let (reads, bound) = arrived(before);
        if reads <= before {
            assert_eq!(bound.unwrap().set.as_deref(), Some("s1"));
            break;
        }
        assert_eq!(bound, on_south, "moved before read {before}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_first_sets_bind_existing_threads_and_agents_to_the_default_once() {
    let mut departed = row("departed", json!({}), Value::Null);
    departed["handoff"] = json!({"state": "departed", "handoffId": "h1", "at": "",
        "environmentId": "e2", "label": "Studio", "threadId": "there"});
    let fake = Fake::start(answering(vec![
        row("old", json!({}), Value::Null),
        row("none", json!({}), Value::Null),
        row("copied", json!({"mcpServers": {"mail": true}}), Value::Null),
        departed,
    ]))
    .await;
    let following = Following::start(&fake, &[], None).await;
    let db = || following.store.db();
    thread_sets::set(&db(), "none", Some(&Binding::default())).unwrap();
    let new = super::agents::new_agent(crate::Permissions::Auto);
    let agent = crate::agents::create(&db(), &following._dir, &new, "fresh").unwrap();
    fake.received(SHELL, 1).await;
    following.apply(sets(Some("everyday"), &[("everyday", &[], &["mail"])]));
    fake.received(COMMAND, 2).await;
    let old = ("old".to_owned(), json!({"mail": true}));
    assert_eq!(pushed(&fake), [("none".to_owned(), none()), old]);
    let bound = |thread: &str| thread_sets::bound(&following.store.db(), thread).unwrap();
    assert_eq!(bound("fresh"), Some(to("everyday")));
    assert_eq!(bound("none"), Some(Binding::default()));
    assert_eq!(bound("copied"), None);
    assert_eq!(bound("departed"), None, "nothing new travels after it");
    let agent = crate::agents::get(&db(), &following._dir, &agent.id).unwrap();
    assert_eq!(agent.unwrap().set.as_deref(), Some("everyday"));

    fake.push(SHELL, vec![updated(row("later", json!({}), Value::Null))]);
    following.apply(sets(Some("everyday"), &[("everyday", &[], &["wiki"])]));
    until("the edited set".to_owned(), || pushed(&fake).len() == 4).await;
    assert_eq!(bound("later"), None, "T3's own new threads get no set");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_event_older_than_what_the_host_read_or_sent_never_makes_it_send_again() {
    let mail = |thread: &str| row(thread, json!({"mcpServers": {"mail": true}}), Value::Null);
    let state = std::sync::Mutex::new((String::new(), 0));
    let fake = Fake::start(move |tag, _, id| {
        let (follower, sent) = &mut *state.lock().unwrap();
        if tag == SHELL {
            let first = follower.is_empty();
            if first {
                id.clone_into(follower);
            }
            let rows = listed(vec![mail("idle"), mail("changed")]);
            return vec![chunk(id, vec![at(if first { 1 } else { 5 }, rows)])];
        }
        *sent += 1;
        let mut answer = vec![ok(id, json!({"sequence": 6 + *sent}))];
        if *sent == 2 {
            let older = [(4, "idle"), (6, "idle"), (9, "changed")];
            let older = older.map(|(sequence, thread)| at(sequence, updated(mail(thread))));
            answer.push(chunk(follower, older.to_vec()));
        }
        answer
    })
    .await;
    let everyday = |server| sets(None, &[("everyday", &[], &[server])]);
    let bound = [("idle", "everyday"), ("changed", "everyday")];
    let following = Following::start(&fake, &bound, Some(everyday("mail"))).await;
    fake.received(SHELL, 1).await;
    apply(&following.store, &everyday("wiki"));
    let settling = following.tools.settle(&following.client, &following.store);
    settling.await.unwrap();
    fake.received(COMMAND, 3).await;
    let sent: Vec<_> = pushed(&fake)
        .into_iter()
        .map(|(thread, _)| thread)
        .collect();
    assert_eq!(sent, ["changed", "idle", "changed"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_never_turns_on_what_a_person_added_to_t3_or_switched_off_there() {
    let own = json!({"enabled": false, "transport": {"type": "http", "url": "https://own"}});
    let settings = json!({
        "mcpServers": {"docs": own},
        "projectSettingsOverrides": {"p": {"mcpServers": {"mail": own, "wiki": {"enabled": true}}}},
        "disabledSkills": ["Review"],
    });
    let fake = Fake::start(move |tag, payload, id| match tag {
        SHELL => vec![chunk(
            id,
            vec![listed(vec![row("idle", json!({}), Value::Null)])],
        )],
        "server.getSettings" => vec![ok(id, settings.clone())],
        "server.updateSettings" => vec![ok(id, payload["patch"].clone())],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let (dir, store) = opened();
    let mut blocks = Blocks::default();
    for server in ["docs", "mail", "wiki"] {
        crate::config::apply(&mut blocks, command_server(server, "mcp", &[]));
    }
    let instructions = [("SKILL.md".to_owned(), "Do it.".to_owned())];
    for skill in ["review", "screen"] {
        blocks
            .skills
            .insert(skill.to_owned(), instructions.clone().into());
    }
    let everyday: &[(&str, &[&str], &[&str])] =
        &[("everyday", &["review", "screen"], &["docs", "mail", "wiki"])];
    let sets = sets(Some("everyday"), everyday);
    store
        .apply(&north(), &blocks, Some(&sets), [&[], &[]], |_| Ok(()))
        .unwrap();
    let client = fake.client().await;
    let homes = Homes::under(&dir.join("meta"));
    let refused = Tools::default().push(&store, &homes, &client).await.refused;
    assert_eq!(refused.keys().collect::<Vec<_>>(), ["docs", "mail"]);
    let own = Binding {
        set: Some("everyday".to_owned()),
        changes: changes(&[("foreign", true)], &[("docs", true), ("other", true)]),
        ..Binding::default()
    };
    thread_sets::set(&store.db(), "idle", Some(&own)).unwrap();

    let threads = ThreadSets::default();
    threads.settle(&client, &store).await.unwrap();
    let sent = &fake.payloads(COMMAND)[0]["toolOverrides"];
    let managed = json!({"mcpServers": {"wiki": true}, "skills": {"screen": true}});
    assert_eq!(*sent, managed);
}

#[test]
fn a_person_lifts_the_limits_of_an_arrived_thread_one_by_one_on_a_host_without_sets() {
    let draw = [("SKILL.md".to_owned(), String::new())];
    let blocks = Blocks {
        mcp_servers: ["mail", "wiki"]
            .map(|name| (name.to_owned(), running(name)))
            .into(),
        skills: ["draw", "liquid-apps"]
            .map(|name| (name.to_owned(), draw.clone().into()))
            .into(),
        ..Default::default()
    };
    let managed = Managed {
        servers: ["mail", "wiki"]
            .map(|name| (name.to_owned(), intended(&running(name))))
            .into(),
        ..Managed::default()
    };
    let offers = Offered::of(None, &blocks, managed, Ceilings::default());
    let arrived = Binding {
        confined: true,
        ..Binding::default()
    };
    let off = changes(&[("draw", false)], &[("mail", false), ("wiki", false)]);
    assert_eq!(offers.tools(&arrived), off);
    let mail = changes(&[], &[("mail", true)]);
    let turned = mail.servers.clone();
    let lifted = offers.switched(Some(&arrived), &SetChoice::Default, mail, &turned);
    let one = changes(&[("draw", false)], &[("mail", true), ("wiki", false)]);
    assert_eq!(offers.tools(&lifted.unwrap()), one);
    let kept = offers.switched(
        Some(&arrived),
        &SetChoice::Default,
        changes(&[], &[]),
        &[].into(),
    );
    assert_eq!(offers.tools(&kept.unwrap()), off);
}

#[test]
fn a_set_that_arrives_late_replaces_an_assumed_no_set_but_no_choice_of_a_person() {
    let (_dir, store) = opened();
    let studio = Studio::of("w1", &[("alpha", "a1", "gh"), ("beta", "b1", "gh")]);
    let hiring = studio.set("hiring", &["beta"]);
    hiring.apply(&store, &[]);
    let offered = store.offered().unwrap();
    let carried = |set: Option<&str>| {
        let set = set.map(str::to_owned);
        let bound = Binding {
            set: set.clone(),
            ..Binding::default()
        };
        CarriedTools {
            workspace: "w1".to_owned(),
            assumed: set.is_none(),
            set,
            given: false,
            changes: changes(&[], &[]),
            ceilings: offered.seen(&bound),
        }
    };
    let on = |thread: &str| {
        let bound = thread_sets::bound(&store.db(), thread).unwrap().unwrap();
        (
            bound.set.clone(),
            offered.tools(&bound).servers.get("beta").copied(),
        )
    };
    for thread in ["left", "chosen"] {
        store.arrive(thread, 1, carried(None), false).unwrap();
        assert_eq!(on(thread), (None, None));
    }
    let nothing = |_: &Offered, bound: Option<&Binding>| Ok(bound.cloned());
    store.rebind("chosen", nothing).unwrap();
    for thread in ["left", "chosen"] {
        store
            .arrive(thread, 2, carried(Some("hiring")), false)
            .unwrap();
    }
    let hiring = Some("hiring".to_owned());
    assert_eq!(on("left"), (hiring.clone(), Some(true)));
    assert_eq!(on("chosen"), (None, None));
    store.arrive("left", 3, carried(None), false).unwrap();
    assert_eq!(on("left").0, hiring);
}

#[test]
fn a_moved_thread_keeps_a_set_its_new_host_knows_and_otherwise_says_that_it_has_none() {
    let (_dir, store) = opened();
    let stopped = "CREATE TRIGGER stopped BEFORE UPDATE ON thread_set
         BEGIN SELECT RAISE(ABORT, 'the host stops after its first write'); END";
    store.db().execute_batch(stopped).unwrap();
    let carried = |workspace: &str, set: Option<&str>| CarriedTools {
        changes: changes(&[], &[("beta", true)]),
        ..carried(workspace, set)
    };
    let mut offered = Offered::default();
    let arrive = |offered: &Offered, thread: &str, carried: CarriedTools| {
        thread_sets::arrive(&store.db(), offered, Some("w1"), thread, 2, carried).unwrap();
        let bound = thread_sets::bound(&store.db(), thread).unwrap();
        (bound, thread_sets::notice(&store.db(), thread).unwrap())
    };
    let known = carried("w1", Some("everyday"));
    let (nothing, left) = (Some(Binding::default()), Some(2));
    let without_sets = arrive(&offered, "t", known.clone());
    let confined = Binding {
        confined: true,
        ..Binding::default()
    };
    assert_eq!(without_sets, (Some(confined), left));

    offered.sets = Some(sets(None, &[("everyday", &[], &["alpha"])]));
    let own = |set: Option<&str>| Binding {
        set: set.map(str::to_owned),
        changes: changes(&[], &[("beta", true)]),
        ..Binding::default()
    };
    for (thread, carried, bound, notice) in [
        ("known", known, Some(own(Some("everyday"))), None),
        ("none", carried("w1", None), Some(own(None)), None),
        ("gone", carried("w1", Some("gone")), nothing.clone(), left),
        ("other", carried("w2", Some("everyday")), nothing, left),
    ] {
        let arrived = arrive(&offered, thread, carried);
        assert_eq!(arrived, (bound, notice), "{thread}");
    }
    let again = arrive(&offered, "known", carried("w1", Some("gone")));
    assert_eq!(
        again,
        (Some(own(Some("everyday"))), None),
        "a replay changes nothing"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_launch_restores_the_earlier_set_only_while_its_own_choice_stands_unused() {
    use super::thread::{SUBSCRIBE, run};
    let fake = Fake::start(|tag, payload, id| match tag {
        SHELL => {
            let threads = ["unused", "switched", "running", "unreadable"]
                .map(|thread| json!({"id": thread, "projectId": "p", "title": "Old"}));
            vec![chunk(
                id,
                vec![json!({"kind": "snapshot", "snapshot": {
                    "projects": [{"id": "p", "workspaceRoot": "/repo"}], "threads": threads}})],
            )]
        }
        SUBSCRIBE if payload["threadId"] == "unreadable" => {
            vec![fail(id, json!([{"_tag": "Die", "defect": "T3 stopped"}]))]
        }
        SUBSCRIBE => {
            let records = if payload["threadId"] == "running" {
                json!({"runs": [run("r1", 1, "running", "m1")]})
            } else {
                json!({})
            };
            vec![chunk(
                id,
                vec![json!({"kind": "snapshot", "snapshotSequence": 1,
                    "projection": projection(records)})],
            )]
        }
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let (_dir, store) = opened();
    let project = crate::Project {
        client: fake.client().await,
        id: "p".to_owned(),
        root: "/repo".to_owned(),
    };
    let tools = ThreadSets::default();
    for (thread, kept) in [
        ("unused", Some(to("earlier"))),
        ("switched", Some(to("newer"))),
        ("running", Some(to("chosen"))),
        ("unreadable", Some(to("chosen"))),
        ("missing", None),
    ] {
        let now = if thread == "switched" {
            "newer"
        } else {
            "chosen"
        };
        thread_sets::set(&store.db(), thread, Some(&to(now))).unwrap();
        let (tried, earlier) = (to("chosen"), Some(to("earlier")));
        let outcome = tools
            .unlaunched(&store, &project, thread, Some(&tried), earlier)
            .await;
        assert_eq!(outcome.is_err(), thread == "unreadable");
        let bound = thread_sets::bound(&store.db(), thread).unwrap();
        assert_eq!(bound, kept, "{thread}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_apply_binds_and_switches_idle_threads_before_it_returns() {
    let fake = Fake::start(answering(vec![bare("idle")])).await;
    let everyday: &[(&str, &[&str], &[&str])] = &[("everyday", &[], &["mail"])];
    let (_dir, store) = applied(&sets(Some("everyday"), everyday));
    let (threads, client) = (ThreadSets::default(), fake.client().await);
    threads.settle(&client, &store).await.unwrap();
    assert_eq!(pushed(&fake), [("idle".to_owned(), json!({"mail": true}))]);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_news_that_tells_something_new_changes_what_the_host_knows_of_its_threads() {
    let fake = Fake::start(answering(vec![bare("idle")])).await;
    let bound = [("idle", "everyday")];
    let following = Following::start(&fake, &bound, Some(everyday(&["mail"]))).await;
    fake.received(COMMAND, 1).await;
    let mut identities = listed(vec![]);
    identities["resolvedRepositoryIdentityRoots"] = json!(["/repo"]);
    fake.push(SHELL, vec![identities, updated(bare("later"))]);
    bind(&following.store, "later", &to("everyday"));
    following.tools.wake();
    fake.received(COMMAND, 2).await;
    following.apply(everyday(&["wiki"]));
    until("both threads have the edited set".to_owned(), || {
        let sent = pushed(&fake).into_iter();
        sent.filter(|(_, on)| on["wiki"] == true).count() == 2
    })
    .await;
    let newer = at(5, updated(holding("idle", "wiki")));
    let older = at(4, updated(holding("idle", "other")));
    fake.push(SHELL, vec![newer, older]);
    fake.received(SHELL, 2).await;
}

fn everyday(servers: &[&str]) -> Sets {
    sets(None, &[("everyday", &[], servers)])
}

fn bind(store: &Store, thread: &str, binding: &Binding) {
    thread_sets::set(&store.db(), thread, Some(binding)).unwrap();
}

fn bare(id: &str) -> Value {
    row(id, json!({}), Value::Null)
}

fn holding(id: &str, server: &str) -> Value {
    row(id, json!({"mcpServers": {server: true}}), Value::Null)
}

fn applied(sets: &Sets) -> (Dir, Store) {
    let (dir, store) = opened();
    apply(&store, sets);
    (dir, store)
}

fn told(fake: &Fake) -> Vec<String> {
    pushed(fake).into_iter().map(|(thread, _)| thread).collect()
}

#[test]
fn a_switch_off_holds_on_a_host_whose_workspace_is_not_up_to_date() {
    let studio = |servers: &[(&'static str, &str, &str)]| {
        let names: Vec<_> = servers.iter().map(|(name, ..)| *name).collect();
        Studio::of("north", servers).set("s1", &names)
    };
    let mail = ("mail", "m1", "gh");
    let post = ("post", "m1", "gh");
    let other = ("mail", "m2", "new");
    let wiki = ("wiki", "w1", "wiki");
    for (behind, now, off) in [
        (studio(&[mail, wiki]), studio(&[post, wiki]), "post"),
        (studio(&[wiki]), studio(&[mail, wiki]), "mail"),
        (studio(&[mail, wiki]), studio(&[post, other, wiki]), "mail"),
    ] {
        let (_dir, here) = now.chosen();
        turn(&here, off, false);
        let bound = chosen(&here);
        let carried = CarriedTools {
            ceilings: here.offered().unwrap().seen(&bound),
            changes: bound.changes,
            ..carried("north", bound.set.as_deref())
        };
        let (_dir, there) = opened();
        behind.apply(&there, &[]);
        there.arrive(THREAD, 1, carried, false).unwrap();
        assert_eq!(given(&there, "mail"), None);
        assert_eq!(given(&there, "wiki"), Some(true));
        if now.servers.contains_key("post") && off == "mail" {
            assert!(
                now.try_apply(&there, &[])
                    .unwrap_err()
                    .contains("two steps")
            );
            studio(&[post, wiki]).apply(&there, &[]);
        }
        now.apply(&there, &[]);
        assert_eq!(given(&there, off), None);
        turn(&there, off, true);
        assert_eq!(given(&there, off), Some(true));
    }
}

#[test]
fn a_switch_off_returns_with_the_same_server_after_undo_but_not_with_a_new_one() {
    let named = |id| Studio::of("north", &[("mail", id, "gh")]).set("s1", &["mail"]);
    let north = named("m1");
    let (_dir, store) = north.chosen();
    turn(&store, "mail", false);
    let empty = Studio::of("north", &[]).set("s1", &[]);
    empty.apply(&store, &[]);
    north.apply(&store, &[]);
    assert_eq!(given(&store, "mail"), None, "deleted, then undone");
    empty.apply(&store, &[]);
    named("m2").apply(&store, &[]);
    assert_eq!(given(&store, "mail"), Some(true), "new server");
    empty.apply(&store, &[]);
    north.apply(&store, &[]);
    assert_eq!(given(&store, "mail"), None, "the original id returns");
    turn(&store, "mail", true);
    empty.apply(&store, &[]);
    north.apply(&store, &[]);
    assert_eq!(given(&store, "mail"), Some(true));
}
