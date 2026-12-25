use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use rusqlite::Connection;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use super::config::command_server;
use super::fake_t3::{Fake, chunk, fail, ok};
use super::thread::{SUBSCRIBE, event, follow_answering, projection};
use super::{Dir, until};
use crate::config::sets::{load as load_sets, save as save_sets};
use crate::config::{Catalog, Choices, Homes, Managed};
use crate::host::{HostThread, thread_summary};
use crate::service::config::Tools;
use crate::service::sets::ThreadSets;
use crate::service::tools::inherited;
use crate::store::Store;
use crate::t3::Client;
use crate::thread_sets::{self, Binding, Offered};
use crate::{
    Block, BlockKind, Blocks, CapabilitySet, CarriedTools, Ceilings, Change, Follows, McpServer,
    Sent, SetChoice, Sets, ThreadSet, ThreadTools, ToolChanges, ToolChoice,
};

pub(super) const SHELL: &str = "orchestration.subscribeShell";
pub(super) const COMMAND: &str = "orchestration.dispatchCommand";
pub(super) const MADE: &str = "orchestration.subscribeThread";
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
                tools: Default::default(),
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

fn managed(sets: &Sets) -> Managed {
    let every = sets.sets.iter();
    Managed {
        servers: every.clone().flat_map(|set| set.servers.clone()).collect(),
        skills: every.flat_map(|set| set.skills.clone()).collect(),
        relayed: sets.limited_servers().into_keys().collect(),
    }
}

fn signing_in(sets: &Sets) -> (Managed, String) {
    let direct = sets.limited_servers()["mail"].clone();
    let mut managed = managed(sets);
    managed.servers.insert(direct.clone());
    (managed, direct)
}

fn offered(sets: Option<Sets>) -> Offered {
    let named = [("SKILL.md".to_owned(), "---\nname: Sketch\n---\n".to_owned())];
    let mut managed = managed(&sets.clone().unwrap_or_default());
    managed
        .skills
        .extend(["draw".to_owned(), "Sketch".to_owned()]);
    let blocks = Blocks {
        skills: [("draw".to_owned(), named.into())].into(),
        ..Default::default()
    };
    Offered::of(sets, &blocks, managed, Ceilings::default())
}

#[test]
fn a_host_that_does_not_tell_yet_who_reaches_lost_tools_is_still_read() {
    fn without<T: serde::Serialize + serde::de::DeserializeOwned>(told: &T) -> T {
        let mut told = serde_json::to_value(told).unwrap();
        told.as_object_mut()
            .unwrap()
            .remove("reaches_lost")
            .unwrap();
        serde_json::from_value(told).unwrap()
    }
    let summary = thread_summary(&row("t", json!({}), Value::Null), None);
    assert_eq!(without(&summary), summary);
    let tools = ThreadTools {
        set: ThreadSet::None,
        changes: ToolChanges::default(),
        pending: false,
        reaches_lost: false,
    };
    assert_eq!(without(&tools), tools);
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
    assert_eq!(before.chosen(&SetChoice::Default, nothing.clone()), None);
    assert_eq!(before.shown(None, &tools), None);
}

#[test]
fn a_limited_server_is_on_only_behind_the_relay_and_its_mark_changes_with_the_choice() {
    let limited = |choice: ToolChoice| {
        let mut all = sets(
            None,
            &[
                ("hiring", &[], &["mail", "wiki"]),
                ("everyday", &[], &["mail"]),
            ],
        );
        all.sets[0].tools = [("mail".to_owned(), choice)].into();
        all
    };
    let selected = |tools: &[(&str, bool)]| {
        let tools = tools.iter().map(|(name, on)| ((*name).to_owned(), *on));
        ToolChoice::Selected(tools.collect())
    };
    let hiring = to("hiring");
    let mut seen = std::collections::BTreeSet::new();
    let one = selected(&[("send", true)]);
    for choice in [ToolChoice::ReadOnly, one.clone(), selected(&[])] {
        let offers = offered(Some(limited(choice.clone())));
        let tools = offers.tools(&hiring);
        assert!(seen.insert(format!("{:?}", tools.servers)));
        assert_eq!(offers.choice(&hiring, "mail"), Some(choice));
        assert_eq!(offers.choice(&hiring, "wiki"), Some(ToolChoice::All));
        assert_eq!(offers.choice(&hiring, "gone"), None);
        let mark = tools
            .servers
            .keys()
            .find(|name| name.contains('#'))
            .unwrap();
        assert_eq!(offers.choice(&hiring, mark), None);
        let copied = offers.shown(None, &tools).unwrap();
        assert_eq!(
            copied.changes,
            changes(&[], &[("mail", true), ("wiki", true)])
        );

        let everyday = to("everyday");
        assert_eq!(offers.tools(&everyday), changes(&[], &[("mail", true)]));
        assert_eq!(offers.choice(&everyday, "mail"), Some(ToolChoice::All));
    }
    let more = selected(&[("send", true), ("delete", false)]);
    let tools = |choice| offered(Some(limited(choice))).tools(&hiring);
    assert_eq!(tools(more), tools(one));
    assert_eq!(
        tools(ToolChoice::All),
        changes(&[], &[("mail", true), ("wiki", true)])
    );

    let waiting = limited(ToolChoice::ReadOnly);
    let unplaced = Managed {
        relayed: Default::default(),
        ..managed(&waiting)
    };
    let offers = Offered::of(
        Some(waiting),
        &Blocks::default(),
        unplaced,
        Ceilings::default(),
    );
    assert_eq!(offers.tools(&hiring), changes(&[], &[("wiki", true)]));
    assert_eq!(offers.choice(&hiring, "mail"), None);
    let everyday = changes(&[], &[("mail", true)]);
    assert_eq!(offers.tools(&to("everyday")), everyday);

    let mut sets = limited(ToolChoice::ReadOnly);
    let (signs_in, entry) = signing_in(&sets);
    let offers = Offered::of(
        Some(sets.clone()),
        &Blocks::default(),
        signs_in.clone(),
        Ceilings::default(),
    );
    assert_eq!(offers.tools(&hiring), changes(&[], &[("wiki", true)]));
    assert_eq!(offers.choice(&hiring, "mail"), None);
    let everyday = offers.tools(&to("everyday"));
    let mark = format!("mail#direct:{entry}");
    let direct = changes(&[], &[(&entry, true), (&mark, true)]);
    assert_eq!(everyday, direct);
    let choice = offers.choice(&to("everyday"), "mail");
    assert_eq!(choice, Some(ToolChoice::All));
    let copied = offers.shown(None, &everyday).unwrap().changes;
    assert_eq!(copied, changes(&[], &[("mail", true)]));
    let unknown = [("mail", true), ("mail#unknown", true)];
    assert_eq!(offers.unknown(&everyday), changes(&[], &unknown));
    let off = [("mail", false), ("mail#unknown", false)];
    let kept = offers.unknown(&changes(&[], &off));
    assert_eq!(kept, changes(&[], &off[..1]));
    sets.sets[1].tools = [("mail".to_owned(), ToolChoice::ReadOnly)].into();
    let (_, next) = signing_in(&sets);
    assert!(
        next != entry,
        "a direct entry belongs to the sets that limit the server"
    );

    let mut own = hiring;
    own.changes = changes(&[], &[("mail", false)]);
    let offers = offered(Some(limited(ToolChoice::ReadOnly)));
    assert_eq!(offers.choice(&own, "mail"), None);
}

pub(super) fn north() -> Follows {
    Follows {
        workspace: "w1".to_owned(),
        name: "North".to_owned(),
    }
}

pub(super) fn apply(store: &Store, sets: &Sets) {
    let (north, blocks) = (north(), Blocks::default());
    let (written, placed) = (|_: &Blocks| Ok(()), |_: &Catalog| managed(sets));
    store
        .apply_placed(
            &north,
            &blocks,
            Some(sets),
            &Choices::default(),
            written,
            placed,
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
}

#[tokio::test(flavor = "multi_thread")]
async fn a_set_brought_by_an_adoption_reaches_t3_only_once_the_agent_exists() {
    let fake = Fake::start(answering(vec![emptied("moved"), emptied("other")])).await;
    let both: &[(&str, &[&str], &[&str])] =
        &[("everyday", &[], &["mail"]), ("hiring", &[], &["wiki"])];
    let following = Following::start(&fake, &[], Some(sets(None, both))).await;
    fake.received(SHELL, 1).await;
    let store = &following.store;
    let arrive = || bring(store, &north().workspace, Some("hiring"), &[]);
    let refuse = || thread_sets::empty_copy(&store.db(), "moved").unwrap();
    let (mail, wiki) = (json!({"mail": true}), json!({"wiki": true}));
    let mut sent = Vec::new();
    for (step, set, servers) in [
        (&arrive as &dyn Fn(), "everyday", &mail),
        (&refuse, "hiring", &wiki),
        (&arrive, "everyday", &mail),
    ] {
        step();
        thread_sets::set(&store.db(), "other", Some(&to(set))).unwrap();
        following.tools.wake();
        sent.push(("other".to_owned(), servers.clone()));
        fake.received(COMMAND, sent.len()).await;
        assert_eq!(pushed(&fake), sent);
    }
    thread_sets::keep_copy(&store.db(), "moved").unwrap();
    following.tools.wake();
    sent.push(("moved".to_owned(), wiki));
    fake.received(COMMAND, sent.len()).await;
    assert_eq!(pushed(&fake), sent);
}

pub(super) fn bring(store: &Store, workspace: &str, set: Option<&str>, limited: &[&str]) {
    let mut ceilings = Ceilings::default();
    for server in limited {
        ceilings.record(&store.offered().unwrap().servers.identity(server), None);
    }
    let carried = CarriedTools {
        assumed: false,
        workspace: workspace.to_owned(),
        given: false,
        set: set.map(str::to_owned),
        changes: ToolChanges::default(),
        ceilings,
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
    let both: &[(&str, &[&str], &[&str])] =
        &[("everyday", &[], &["mail"]), ("hiring", &[], &["wiki"])];
    let following = Following::start(&fake, &[], Some(sets(None, both))).await;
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
    let both: &[(&str, &[&str], &[&str])] =
        &[("everyday", &[], &["mail"]), ("hiring", &[], &["wiki"])];
    let (_dir, store) = opened();
    apply(&store, &sets(Some("everyday"), both));
    let arrives = |set: &str, given: bool| {
        let carried = CarriedTools {
            assumed: false,
            workspace: store.follows().unwrap().unwrap().workspace,
            set: Some(set.to_owned()),
            given,
            changes: ToolChanges::default(),
            ceilings: Ceilings::default(),
        };
        let bound = store.arrive("moved", 1, carried, false).unwrap();
        (bound.unwrap().set.unwrap(), given_only(&store))
    };
    assert_eq!(arrives("everyday", true), ("everyday".to_owned(), true));
    assert_eq!(arrives("hiring", false), ("hiring".to_owned(), false));
    assert_eq!(arrives("everyday", true), ("hiring".to_owned(), false));
}

fn given_only(store: &Store) -> bool {
    thread_sets::only_given(&store.db(), "moved").unwrap()
}

#[test]
fn a_refused_adoption_leaves_the_set_the_host_had_given_the_thread() {
    let both: &[(&str, &[&str], &[&str])] =
        &[("everyday", &[], &["mail"]), ("hiring", &[], &["wiki"])];
    let (_dir, store) = opened();
    let sets = sets(Some("everyday"), both);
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
    let again = CarriedTools {
        assumed: false,
        workspace: north().workspace,
        given: false,
        set: Some("everyday".to_owned()),
        changes: ToolChanges::default(),
        ceilings: Ceilings::default(),
    };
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
            servers: servers.iter().map(|name| (*name).to_owned()).collect(),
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
async fn a_sub_agent_of_an_arriving_thread_gets_its_limits_but_no_set() {
    let fake = Fake::start(|tag, asked, id| match tag {
        MADE => vec![chunk(id, vec![made_by(&asked["threadId"])])],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let (_dir, store) = opened();
    apply(&store, &sets(None, &[("hiring", &[], &["wiki"])]));
    let client = fake.client().await;
    let child = "copy-of-moved";
    let north = north().workspace;
    for (workspace, limited) in [
        (&*north, &[][..]),
        (&*north, &["wiki"]),
        ("elsewhere", &["wiki"]),
    ] {
        bring(&store, workspace, Some("hiring"), limited);
        for first in [true, false] {
            let made = inherited(&client, &store, child, crate::util::TIMEOUT).await;
            let told = made.unwrap().is_some();
            assert_eq!(
                told,
                first && !limited.is_empty(),
                "{workspace} {limited:?}"
            );
        }
        let sql = "SELECT EXISTS
             (SELECT 1 FROM thread_set WHERE thread = ?1 AND set_id IS NOT NULL)";
        let read = store.db().query_row(sql, [child], |row| row.get(0));
        let with_set: bool = read.unwrap();
        assert!(!with_set, "{workspace} {limited:?}");
        let choice = SetChoice::Id("hiring".to_owned());
        let bound = store.rebind(child, |offered, earlier| {
            assert_eq!(earlier.is_some(), !limited.is_empty());
            Ok(offered.switched(earlier, &choice, ToolChanges::default(), &BTreeMap::new()))
        });
        let tools = store.offered().unwrap().tools(&bound.unwrap().unwrap());
        assert_eq!(tools.servers.contains_key("wiki"), workspace == north);
        thread_sets::forget(&store.db(), child).unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_limit_a_sub_agent_takes_from_its_maker_reaches_t3_at_once() {
    let own = json!({"mcpServers": {"mail": true, "wiki": true}});
    let fake = Fake::start({
        let maker = row("moved", own.clone(), json!("run-1"));
        move |tag, asked, id| match tag {
            SHELL => vec![chunk(id, vec![listed(vec![maker.clone()])])],
            MADE => vec![chunk(id, vec![made_by(&asked["threadId"])])],
            _ => vec![ok(id, json!({}))],
        }
    })
    .await;
    let mut hiring = sets(None, &[("hiring", &[], &["mail", "wiki"])]);
    hiring.sets[0].tools = [("mail".to_owned(), ToolChoice::ReadOnly)].into();
    let following = Following::start(&fake, &[], Some(hiring)).await;
    fake.received(SHELL, 1).await;
    bring(
        &following.store,
        &north().workspace,
        Some("hiring"),
        &["wiki"],
    );
    following.tools.wake();
    fake.push(SHELL, vec![updated(row("copy-of-moved", own, Value::Null))]);
    fake.received(COMMAND, 1).await;
    let left = json!({"mail": true, "mail#unknown": true});
    assert_eq!(pushed(&fake), [("copy-of-moved".to_owned(), left)]);
}

fn made_by(thread: &Value) -> Value {
    let parent = thread.as_str().and_then(|id| id.strip_prefix("copy-of-"));
    json!({"kind": "snapshot", "projection": {
        "thread": {"createdBy": "agent", "lineage": {"parentThreadId": parent}}, "messages": []}})
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_limit_reopens_idle_copies_and_unknown_threads_that_had_the_server_before() {
    let threads = [
        "everyday",
        "hiring",
        "copy-of-hiring",
        "copy-of-copy-of-hiring",
        "lone",
    ];
    let mail = json!({"mcpServers": {"mail": true}});
    let mut rows: Vec<_> = threads
        .map(|thread| row(thread, mail.clone(), Value::Null))
        .into();
    let wiki = json!({"mcpServers": {"wiki": true}});
    rows.push(row("other", wiki, Value::Null));
    let fake = Fake::start(move |tag, asked, id| match tag {
        SHELL => vec![chunk(id, vec![listed(rows.clone())])],
        MADE => vec![chunk(id, vec![made_by(&asked["threadId"])])],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let mut both = sets(
        None,
        &[("hiring", &[], &["mail"]), ("everyday", &[], &["mail"])],
    );
    let bound = [("hiring", "hiring"), ("everyday", "everyday")];
    let following = Following::start(&fake, &bound, Some(both.clone())).await;
    fake.received(SHELL, 1).await;
    let latest = || -> BTreeMap<String, Value> { pushed(&fake).into_iter().collect() };
    let all = |servers: [Value; 5]| -> BTreeMap<String, Value> {
        threads
            .map(str::to_owned)
            .into_iter()
            .zip(servers)
            .collect()
    };
    both.sets[0].tools = [("mail".to_owned(), ToolChoice::ReadOnly)].into();
    following.apply(both.clone());
    fake.received(COMMAND, 4).await;
    let on = json!({"mail": true});
    let limited = json!({"mail": true, "mail#read-only": true});
    let unknown = json!({"mail": true, "mail#unknown": true});
    let [one, two, three] = [(); 3].map(|()| limited.clone());
    let mut behind = all([on.clone(), one, two, three, unknown.clone()]);
    behind.remove("everyday");
    assert_eq!(latest(), behind);
    let bound = thread_sets::all(&following.store.db()).unwrap();
    assert_eq!(bound.len(), 4);
    assert_eq!(bound["copy-of-copy-of-hiring"], to("hiring"));

    let (signs_in, entry) = signing_in(&both);
    following.store.hold(&signs_in).unwrap();
    following.tools.wake();
    fake.received(COMMAND, 8).await;
    let direct = json!({&entry: true, format!("mail#direct:{entry}"): true});
    let [one, two, three] = [(); 3].map(|()| none());
    assert_eq!(
        latest(),
        all([direct.clone(), one, two, three, unknown.clone()])
    );

    let stray = json!({"mcpServers": direct});
    fake.push(SHELL, vec![updated(row("stray", stray, Value::Null))]);
    fake.received(COMMAND, 9).await;
    assert_eq!(latest()["stray"], unknown);

    both.sets[0].tools.clear();
    following.apply(both);
    fake.received(COMMAND, 15).await;
    assert_eq!(latest().len(), 6);
    for (thread, servers) in latest() {
        assert_eq!(servers, on, "{thread}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_silent_look_for_a_threads_maker_is_repeated_and_later_each_time() {
    let (_dir, store) = opened();
    let store = Arc::new(store);
    let mut both = sets(
        None,
        &[("hiring", &[], &["mail"]), ("everyday", &[], &["mail"])],
    );
    both.sets[0].tools = [("mail".to_owned(), ToolChoice::ReadOnly)].into();
    apply(&store, &both);
    thread_sets::set(&store.db(), "hiring", Some(&to("hiring"))).unwrap();
    let unknown = json!({"mcpServers": {"mail": true, "mail#unknown": true}});
    let threads = ["copy-of-gone", "copy-of-hiring"];
    let rows = threads.map(|thread| row(thread, unknown.clone(), Value::Null));
    let (chosen, asks) = (store.clone(), Arc::new(std::sync::Mutex::new(Vec::new())));
    let asked_at = asks.clone();
    let fake = Fake::start(move |tag, asked, id| match tag {
        SHELL => vec![chunk(id, vec![listed(rows.to_vec())])],
        MADE if asked["threadId"] == "copy-of-gone" => {
            let refusal = json!([{"_tag": "Fail", "error": {"message": "Not found."}}]);
            vec![fail(id, refusal)]
        }
        MADE => {
            if asked["threadId"] == "copy-of-hiring" {
                let mut asks = asked_at.lock().unwrap();
                asks.push(std::time::Instant::now());
                if asks.len() < 3 {
                    return Vec::new();
                }
            }
            if asked["threadId"] == "copy-of-copy-of-hiring" {
                let everyday = to("everyday");
                let thread = asked["threadId"].as_str().unwrap();
                thread_sets::set(&chosen.db(), thread, Some(&everyday)).unwrap();
            }
            vec![chunk(id, vec![made_by(&asked["threadId"])])]
        }
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let client = fake.client().await;
    let [answer, retry] = [250, 200].map(std::time::Duration::from_millis);
    let threads = ThreadSets::waiting(answer, retry);
    tokio::select! {
        ended = threads.follow(&client, &store, || {}) => panic!("{ended:?}"),
        () = fake.received(COMMAND, 1) => {}
    }
    let limited = json!({"mail": true, "mail#read-only": true});
    assert_eq!(pushed(&fake), [("copy-of-hiring".to_owned(), limited)]);
    let looked = fake.payloads(MADE).into_iter();
    let gone = looked.filter(|asked| asked["threadId"] == "copy-of-gone");
    assert_eq!(gone.count(), 1);
    let asks = asks.lock().unwrap().clone();
    assert_eq!(asks.len(), 3);
    assert!(asks[2] - asks[1] >= 2 * retry, "{asks:?}");

    let patient = std::time::Duration::from_secs(20);
    let late = inherited(&client, &store, "copy-of-copy-of-hiring", patient);
    assert_eq!(late.await, Ok(Some(to("everyday"))));
    let bound = thread_sets::all(&store.db()).unwrap();
    assert_eq!(bound["copy-of-copy-of-hiring"], to("everyday"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_thread_waits_while_other_threads_change_and_tries_again_once_it_changed() {
    let mail = || json!({"mcpServers": {"mail": true}});
    let refusal = json!([{"_tag": "Fail", "error": {"message": "Wait."}}]);
    let mut working = row("working", mail(), Value::Null);
    working["pendingBackgroundTasks"] = json!([{"id": "task"}]);
    let threads = vec![row("refused", mail(), Value::Null), working];
    let fake = Fake::start(move |tag, command, id| match tag {
        SHELL => vec![chunk(id, vec![listed(threads.clone())])],
        _ if command["threadId"] == "refused" => vec![fail(id, refusal.clone())],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let bound = ["refused", "working", "last"].map(|thread| (thread, "everyday"));
    let everyday = sets(None, &[("everyday", &[], &["wiki"])]);
    let _following = Following::start(&fake, &bound, Some(everyday)).await;
    fake.received(COMMAND, 1).await;
    for _ in 0..20 {
        fake.push(SHELL, vec![updated(emptied("other"))]);
    }
    fake.push(SHELL, vec![updated(row("last", mail(), Value::Null))]);
    until("the last thread's tools".to_owned(), || {
        pushed(&fake).iter().any(|(thread, _)| thread == "last")
    })
    .await;
    let threads = |fake: &Fake| -> Vec<String> {
        pushed(fake).into_iter().map(|(thread, _)| thread).collect()
    };
    assert_eq!(threads(&fake), ["refused", "last"]);

    for run in [json!("run-1"), Value::Null] {
        fake.push(SHELL, vec![updated(row("refused", mail(), run))]);
    }
    fake.received(COMMAND, 3).await;
    assert_eq!(threads(&fake)[2], "refused");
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
fn a_host_counts_the_listed_threads_that_use_each_set_without_an_agents_own() {
    let (dir, store) = opened();
    let db = store.db();
    let new = super::agents::new_agent(crate::Permissions::Auto);
    crate::agents::create(&db, &dir, &new, "own").unwrap();
    for (thread, set) in [
        ("a", "s1"),
        ("b", "s1"),
        ("c", "s2"),
        ("d", "s2"),
        ("own", "s1"),
        ("unlisted", "s2"),
    ] {
        thread_sets::set(&db, thread, Some(&to(set))).unwrap();
    }
    thread_sets::set(&db, "e", Some(&Binding::default())).unwrap();
    thread_sets::forget(&db, "d").unwrap();
    let listed = ["a", "b", "c", "d", "e", "own"].map(str::to_owned);
    let counted = thread_sets::counted(&db, &listed.into()).unwrap();
    assert_eq!(counted, [("s1".to_owned(), 2), ("s2".to_owned(), 1)].into());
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
    let kept = apply("second", &[("mail", "m2")], &[gone]);
    let stays = changes(&[], &[("mail", false), ("wiki", true)]);
    assert_eq!(kept, Some(stays));
    let replaced = apply("second", &[("mail", "m3")], &[]);
    assert_eq!(replaced, Some(changes(&[], &[("wiki", true)])));
}

#[derive(Clone, Default)]
struct Studio {
    name: &'static str,
    servers: BTreeMap<&'static str, (String, String)>,
    sets: Vec<CapabilitySet>,
}

impl Studio {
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

    fn set(mut self, id: &str, servers: &[(&str, ToolChoice)]) -> Self {
        let named = servers.iter().map(|(name, _)| (*name).to_owned());
        let limited = servers.iter().filter(|(_, choice)| choice.is_limited());
        self.sets.push(CapabilitySet {
            id: id.to_owned(),
            name: id.to_owned(),
            servers: named.collect(),
            tools: limited
                .map(|(name, choice)| ((*name).to_owned(), choice.clone()))
                .collect(),
            ..CapabilitySet::default()
        });
        self
    }

    fn apply(&self, store: &Store, overwrite: &[Block]) {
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
        let written = store.apply(&follows, &blocks, Some(&sets), [overwrite, &[]], |_| Ok(()));
        written.unwrap();
        let held = store.current().unwrap().blocks.mcp_servers;
        let placed = Managed {
            servers: held.into_keys().collect(),
            relayed: sets.limited_servers().into_keys().collect(),
            ..Managed::default()
        };
        store.hold(&placed).unwrap();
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

fn given(store: &Store, server: &str) -> Option<ToolChoice> {
    store.offered().unwrap().choice(&chosen(store), server)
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
fn a_thread_never_gets_more_of_a_limited_server_when_its_limit_is_lost() {
    let reads = ToolChoice::ReadOnly;
    let north = Studio::of("north", &[("mail", "m1", "mail")]);
    let limited = north.clone().set("s1", &[("mail", reads.clone())]);
    let south = Studio::of("south", &[("wiki", "w1", "wiki")]);
    let without = north.clone().set("s1", &[]);
    let whole = north.clone().set("s1", &[("mail", ToolChoice::All)]);
    let renamed = Studio::of("south", &[("post", "m1", "mail")]);
    let wider = renamed.clone().set("s1", &[("post", ToolChoice::All)]);
    let same = renamed.clone().set("s1", &[("post", reads.clone())]);
    let away = |studio: &Studio| Studio {
        name: "south",
        ..studio.clone()
    };
    for (next, server, expected) in [
        (&south, "mail", None),
        (&renamed, "post", None),
        (&without, "mail", None),
        (&away(&without), "mail", None),
        (&wider, "post", None),
        (&away(&whole), "mail", None),
        (&same, "post", Some(reads.clone())),
        (&whole, "mail", Some(ToolChoice::All)),
    ] {
        let (_dir, store) = opened();
        without.apply(&store, &[]);
        choose(&store, Some("s1"), &[("mail", true)]);
        assert_eq!(given(&store, "mail"), Some(ToolChoice::All));
        limited.apply(&store, &[]);
        assert_eq!(given(&store, "mail"), Some(reads.clone()));
        next.apply(&store, &[]);
        assert_eq!(given(&store, server), expected, "{} {server}", next.name);
        limited.apply(&store, &[]);
        assert_ne!(given(&store, "mail"), Some(ToolChoice::All));
    }
}

#[test]
fn a_thread_nobody_knows_loses_a_server_whose_limit_went_with_the_workspace() {
    let north = Studio::of("north", &[("mail", "m1", "mail")]);
    let limited = north.clone().set("s1", &[("mail", ToolChoice::ReadOnly)]);
    let after = |next: &Studio, servers: &[(&str, bool)]| {
        let (_dir, store) = opened();
        limited.apply(&store, &[]);
        next.apply(&store, &[]);
        let offered = store.offered().unwrap();
        offered.unknown(&changes(&[], servers)).servers
    };
    let all = changes(&[], &[("mail", true)]).servers;
    let nothing = changes(&[], &[("#none", true)]).servers;
    let south = Studio::of("south", &[]);
    for mark in ["mail#read-only", "mail#unknown"] {
        let held = [("mail", true), (mark, true)];
        assert_eq!(after(&north, &held), all, "its own Workspace opened it");
        assert_eq!(after(&south, &held), nothing);
    }
    assert_eq!(after(&north, &[("mail", true)]), all);
    let direct = [("mail-direct", true), ("mail#direct:mail-direct", true)];
    for held in [&[("mail", true)][..], &direct] {
        assert_eq!(after(&south, held), nothing);
    }
    let renamed = Studio::of("south", &[("post", "x1", "mail")]);
    assert_eq!(after(&renamed, &[("post", true)]), nothing);
    let other = Studio::of("south", &[("post", "x1", "post")]);
    let post = changes(&[], &[("post", true)]).servers;
    assert_eq!(after(&other, &[("post", true)]), post);
}

#[test]
fn an_own_change_follows_the_server_the_host_holds_after_a_move() {
    let north = [("mail", "m1", "mail"), ("post", "p1", "post")];
    for (own, overwrite, expected) in [
        ([true, false], true, true),
        ([false, true], true, false),
        ([true, false], false, false),
        ([false, true], false, false),
        ([true, true], false, true),
    ] {
        let (_dir, store) = opened();
        Studio::of("north", &north).apply(&store, &[]);
        choose(&store, None, &[("mail", own[0]), ("post", own[1])]);
        let overwrite = overwrite.then(|| block("post"));
        let south = Studio::of("south", &[("post", "m1", "mail")]);
        south.apply(&store, overwrite.as_slice());
        let on = chosen(&store).changes.servers["post"];
        assert_eq!(on, expected, "{own:?} {overwrite:?}");
    }
}

#[test]
fn a_server_the_host_keeps_stays_limited_when_its_name_means_another_one_elsewhere() {
    let north = Studio::of("north", &[("mail", "m1", "mail")]);
    let north = north.set("s1", &[("mail", ToolChoice::ReadOnly)]);
    let south = Studio::of("south", &[("mail", "x1", "other"), ("post", "m1", "mail")]);
    let south = south.set("s1", &[("mail", ToolChoice::All)]);
    let (_dir, store) = opened();
    north.apply(&store, &[]);
    choose(&store, Some("s1"), &[]);
    south.apply(&store, &[]);
    assert_eq!(given(&store, "mail"), None);
}

#[test]
fn a_limit_outlives_its_set_its_name_its_id_and_any_number_of_moves() {
    let reads = ToolChoice::ReadOnly;
    let mail = |workspace, name, id, run| Studio::of(workspace, &[(name, id, run)]);
    let north = mail("north", "mail", "m1", "gh").set("s1", &[("mail", reads.clone())]);
    let all = |studio: Studio, name| studio.set("s1", &[(name, ToolChoice::All)]);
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
        choose(&store, Some("s1"), &[]);
        for studio in &moves {
            studio.apply(&store, &[]);
        }
        assert_eq!(given(&store, server), None, "{server}");
        assert_eq!(own_shown(&store), changes(&[], &[(server, false)]).servers);
        north.apply(&store, &[]);
        assert_eq!(given(&store, "mail"), Some(reads.clone()), "at home again");
        moves.last().unwrap().apply(&store, &[]);
        turn(&store, server, true);
        assert_eq!(given(&store, server), Some(ToolChoice::All));
    }
}

#[test]
fn a_server_switched_off_stays_off_past_a_workspace_without_it_until_a_person_turns_it_on() {
    let mail = |workspace| {
        let studio = Studio::of(workspace, &[("mail", "m1", "gh"), ("wiki", "w1", "wiki")]);
        studio.set(
            "s1",
            &[("mail", ToolChoice::All), ("wiki", ToolChoice::All)],
        )
    };
    let (_dir, store) = opened();
    mail("north").apply(&store, &[]);
    choose(&store, Some("s1"), &[]);
    turn(&store, "mail", false);
    Studio::of("south", &[]).apply(&store, &[]);
    mail("west").apply(&store, &[]);
    assert_eq!(given(&store, "mail"), None);
    turn(&store, "wiki", false);
    turn(&store, "wiki", true);
    assert_eq!(given(&store, "mail"), None, "only wiki was turned");
    assert_eq!(given(&store, "wiki"), Some(ToolChoice::All));
    switch(&store, Some("s1"), BTreeMap::new(), &[]);
    assert_eq!(given(&store, "mail"), None, "a set turns no single one on");
    turn(&store, "mail", true);
    mail("north").apply(&store, &[]);
    assert_eq!(given(&store, "mail"), Some(ToolChoice::All));
}

#[test]
fn turning_another_server_does_not_make_a_lost_limit_a_persons_off() {
    let servers = [("mail", "m1", "gh"), ("wiki", "w1", "wiki")];
    let named = |workspace, choice| {
        Studio::of(workspace, &servers).set("s1", &[("mail", choice), ("wiki", ToolChoice::All)])
    };
    let north = named("north", ToolChoice::ReadOnly);
    let (_dir, store) = opened();
    north.apply(&store, &[]);
    choose(&store, Some("s1"), &[]);
    named("south", ToolChoice::All).apply(&store, &[]);
    turn(&store, "wiki", false);
    assert_eq!(given(&store, "mail"), None);
    north.apply(&store, &[]);
    assert_eq!(given(&store, "mail"), Some(ToolChoice::ReadOnly));
    assert_eq!(given(&store, "wiki"), None);
}

#[test]
fn turning_a_server_on_leaves_another_one_that_only_shares_its_name_limited() {
    let all = |workspace, id, run| {
        let studio = Studio::of(workspace, &[("mail", id, run)]);
        studio.set("s1", &[("mail", ToolChoice::All)])
    };
    let north = Studio::of("north", &[("mail", "m1", "gh")]);
    let (_dir, store) = opened();
    let reads = [("mail", ToolChoice::ReadOnly)];
    north.set("s1", &reads).apply(&store, &[]);
    choose(&store, Some("s1"), &[]);
    all("south", "x1", "other").apply(&store, &[block("mail")]);
    assert_eq!(given(&store, "mail"), None);
    turn(&store, "mail", true);
    assert_eq!(given(&store, "mail"), Some(ToolChoice::All));
    all("west", "x2", "gh").apply(&store, &[block("mail")]);
    assert_eq!(given(&store, "mail"), None);
}

#[test]
fn an_overwrite_holds_a_limit_that_its_own_workspace_had_opened() {
    let mail = |run| Studio::of("north", &[("mail", "m1", run)]);
    let set = |studio: Studio, choice| studio.set("s1", &[("mail", choice)]);
    let (_dir, store) = opened();
    Studio::of("west", &[("mail", "x1", "theirs")]).apply(&store, &[]);
    set(mail("ours"), ToolChoice::ReadOnly).apply(&store, &[]);
    choose(&store, Some("s1"), &[]);
    let open = set(mail("ours"), ToolChoice::All);
    open.apply(&store, &[]);
    assert_eq!(given(&store, "mail"), Some(ToolChoice::All));
    open.apply(&store, &[block("mail")]);
    assert_eq!(given(&store, "mail"), None);
}

#[test]
fn a_copied_a_sub_agents_and_a_carried_thread_keep_what_limits_them() {
    let mail = |workspace, choice| {
        let studio = Studio::of(workspace, &[("mail", "m1", "gh")]);
        studio.set("s1", &[("mail", choice)])
    };
    let (_dir, store) = opened();
    mail("north", ToolChoice::ReadOnly).apply(&store, &[]);
    choose(&store, Some("s1"), &[]);
    let south = mail("south", ToolChoice::All);
    south.apply(&store, &[]);
    let of = |store: &Store, thread: &str| {
        let bound = thread_sets::bound(&store.db(), thread).unwrap().unwrap();
        store.offered().unwrap().choice(&bound, "mail")
    };
    thread_sets::copy(&store.db(), THREAD, "copy").unwrap();
    let parent = chosen(&store);
    thread_sets::inherit(&store.db(), "made", &parent).unwrap();
    assert_eq!([of(&store, "copy"), of(&store, "made")], [None, None]);

    let carried = |set: &str| {
        let bound = chosen(&store);
        CarriedTools {
            assumed: false,
            workspace: "south".to_owned(),
            given: false,
            set: Some(set.to_owned()),
            changes: bound.changes,
            ceilings: bound.ceilings,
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
        assert_eq!(offered.choice(&bound, "mail"), None, "{thread}");
    }
}

#[test]
fn an_own_on_ends_with_the_hosts_version_it_was_given_for() {
    let mail = |run| Studio::of("south", &[("mail", "x1", run)]);
    let (on, off) = (changes(&[], &[("mail", true)]).servers, BTreeMap::new());
    let (_dir, store) = opened();
    let own = || chosen(&store).changes.servers;
    Studio::of("north", &[("mail", "m1", "theirs")]).apply(&store, &[]);
    choose(&store, None, &[("mail", true)]);
    mail("ours").apply(&store, &[]);
    mail("newer").apply(&store, &[]);
    assert_eq!(own(), on, "the host still has its version");
    mail("newer").apply(&store, &[block("mail")]);
    assert_eq!(own(), off, "the Workspace's version replaced it");

    choose(&store, None, &[("mail", true)]);
    mail("newest").apply(&store, &[]);
    assert_eq!(own(), on, "the Workspace edited its own");
    mail("newest").apply(&store, &[block("mail")]);
    assert_eq!(own(), on, "nothing was replaced");
}

#[test]
fn an_own_on_for_the_hosts_version_follows_no_rename_of_the_workspaces() {
    let south = |name| Studio::of("south", &[(name, "x1", "ours")]);
    for away in [false, true] {
        let (_dir, store) = opened();
        Studio::of("north", &[("mail", "m1", "theirs")]).apply(&store, &[]);
        south("mail").apply(&store, &[]);
        choose(&store, None, &[("mail", true)]);
        let mut next = south("post");
        if away {
            next.name = "north";
        }
        next.apply(&store, &[]);
        assert_eq!(given(&store, "post"), None);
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

    fn choice(&mut self) -> ToolChoice {
        let on = [("read", self.roll(2) == 0), ("send", self.roll(2) == 0)];
        match self.roll(6) {
            0..=3 => ToolChoice::All,
            4 => ToolChoice::ReadOnly,
            _ => ToolChoice::Selected(on.map(|(tool, on)| (tool.to_owned(), on)).into()),
        }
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
                let named = SERVERS.map(|server| (server, self.choice()));
                let named = named.into_iter().filter(|_| self.roll(3) > 0);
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

fn reaches(store: &Store) -> BTreeMap<&'static str, (ToolChoice, McpServer)> {
    let (held, bound, offered) = (held(store), chosen(store), store.offered().unwrap());
    let reach = |server| {
        let given = offered.choice(&bound, server)?;
        Some((server, (given, held[server].clone())))
    };
    SERVERS.into_iter().filter_map(reach).collect()
}

#[derive(Clone, PartialEq, Debug)]
struct Seen {
    server: [Option<String>; 3],
    most: Option<ToolChoice>,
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
        let sets = store.current().unwrap().sets.unwrap().sets;
        let set = sets.iter().find(|set| Some(&set.id) == bound.set.as_ref());
        for (name, server) in Self::servers(store) {
            let limit = set.and_then(|set| set.limit(name)).cloned().map(Some);
            let off = (bound.changes.servers.get(name) == Some(&false)).then_some(None);
            for most in [limit, off].into_iter().flatten() {
                self.0.push(Seen {
                    server: server.clone(),
                    most,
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
            let given = set.and_then(|set| set.limit(name)).cloned();
            let given = given.unwrap_or_default();
            let mut bounds = self
                .0
                .iter()
                .filter(|seen| seen.fixed && seen.meets(server));
            let fits =
                bounds.all(|seen| seen.most.as_ref().is_some_and(|most| given.is_within(most)));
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
            let relayed = unknown.contains_key(&format!("{name}#unknown"));
            let off = relayed || !unknown.contains_key(*name);
            let bound = bounds.any(|seen| seen.meets(server));
            assert!(off || !bound, "{why}: an unknown thread has {name}");
        }
        for (name, (now, _)) in &reached {
            let server = &servers[*name];
            let by_set = set.is_some_and(|set| set.servers.contains(*name));
            for seen in self.0.iter().filter(|seen| seen.meets(server)) {
                let most = seen.most.as_ref();
                let fits = most.is_some_and(|most| now.is_within(most));
                let bounds = seen.fixed || !by_set;
                assert!(
                    fits || !bounds,
                    "{why}: {name} {now:?} of {server:?} is past {seen:?}"
                );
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
fn nothing_but_a_person_turning_it_on_gives_a_thread_more_of_a_server_than_it_ever_had() {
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
        for (server, (_, run)) in reaches(&store) {
            let stayed = had.get(server) == Some(&run) && before.contains_key(server);
            let followed = followed([&here, &there], &had, server, &run);
            assert!(
                by_set.contains(server) || stayed || followed,
                "{why}: {server} {run:?}"
            );
        }
        here = there;
    }
    assert!(kept > steps / 30, "{kept} servers stayed on");
    assert!(turned > steps / 8, "{turned} servers were turned on");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_switch_shows_at_once_and_a_refused_one_returns_t3_s_words_and_keeps_the_set() {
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
    let (_dir, store) = opened();
    let both: &[(&str, &[&str], &[&str])] =
        &[("everyday", &[], &["mail"]), ("hiring", &[], &["wiki"])];
    apply(&store, &sets(None, both));
    let (threads, turned) = (ThreadSets::default(), BTreeMap::new());
    for (set, answer) in [("everyday", Ok(())), ("hiring", Err(BUSY.to_owned()))] {
        let wanted = SetChoice::Id(set.to_owned());
        let switched = threads.switch(&store, &thread, &wanted, ToolChanges::default(), &turned);
        assert_eq!(switched.await, answer);
        let bound = thread_sets::bound(&store.db(), "thread-1").unwrap();
        assert_eq!(bound, Some(to("everyday")));
        assert_eq!(thread.tools(), changes(&[], &[("mail", true)]));
    }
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
        fake.push(SUBSCRIBE, vec![event(sequence, "thread.updated", taken)]);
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
async fn a_switch_during_which_the_host_moved_is_refused_and_lifts_no_limit() {
    let mail = |workspace, choice| {
        let studio = Studio::of(workspace, &[("mail", "m1", "gh")]);
        studio.set("s1", &[("mail", choice)])
    };
    let (_dir, store) = opened();
    let store = Arc::new(store);
    mail("north", ToolChoice::ReadOnly).apply(&store, &[]);
    choose(&store, Some("s1"), &[]);
    let moving = Arc::clone(&store);
    let answer = move |tag: &str, _: &Value, id: &str| {
        if tag == COMMAND {
            mail("south", ToolChoice::All).apply(&moving, &[]);
        }
        vec![ok(id, json!({}))]
    };
    let (_fake, thread) = follow_answering(projection(json!({})), 1, answer).await;
    let (set, turned) = (SetChoice::Id("s1".to_owned()), [("mail".to_owned(), true)]);
    let threads = ThreadSets::default();
    let turned = turned.into();
    let switched = threads.switch(&store, &thread, &set, ToolChanges::default(), &turned);
    assert!(switched.await.is_err());
    assert_eq!(given(&store, "mail"), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_switch_uses_one_state_of_the_host_whenever_the_host_moves_meanwhile() {
    let (_dir, store) = opened();
    let state = |workspace, choice| {
        let studio = Studio::of(workspace, &[("mail", "m1", "gh")]);
        studio.set("s1", &[("mail", choice)]).apply(&store, &[]);
        let db = store.db();
        let bound = thread_sets::bound(&db, THREAD).unwrap();
        (load_sets(&db).unwrap().unwrap(), bound)
    };
    state("north", ToolChoice::ReadOnly);
    choose(&store, Some("s1"), &[]);
    let north = state("north", ToolChoice::ReadOnly);
    let south = state("south", ToolChoice::All);
    assert_ne!(north.1, south.1, "the move holds the limit");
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
        studio.set("s1", &[("mail", ToolChoice::ReadOnly)])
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
            assumed: false,
            workspace: "north".to_owned(),
            given: false,
            set: Some("s1".to_owned()),
            changes: changes(&[], &[("mail", true)]),
            ceilings: Ceilings::default(),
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
async fn an_apply_switches_idle_threads_on_before_it_returns() {
    let idle = row("idle", json!({}), Value::Null);
    let fake = Fake::start(answering(vec![idle])).await;
    let (_dir, store) = opened();
    let everyday: &[(&str, &[&str], &[&str])] = &[("everyday", &[], &["mail"])];
    apply(&store, &sets(Some("everyday"), everyday));
    let (threads, client) = (ThreadSets::default(), fake.client().await);
    threads.settle(&client, &store).await.unwrap();
    assert_eq!(pushed(&fake), [("idle".to_owned(), json!({"mail": true}))]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_apply_switches_each_thread_once_while_the_host_follows_t3() {
    let state = std::sync::Mutex::new((String::new(), json!({}), 1));
    let fake = Fake::start(move |tag, command, id| {
        let (follower, tools, sequence) = &mut *state.lock().unwrap();
        if tag == SHELL {
            if follower.is_empty() {
                id.clone_into(follower);
            }
            let idle = row("idle", tools.clone(), Value::Null);
            return vec![chunk(id, vec![at(*sequence, listed(vec![idle]))])];
        }
        *tools = command["toolOverrides"].clone();
        *sequence += 1;
        let shown = at(*sequence, updated(row("idle", tools.clone(), Value::Null)));
        let answer = ok(id, json!({"sequence": *sequence}));
        vec![chunk(follower, vec![shown]), answer]
    })
    .await;
    let everyday = |server| sets(None, &[("everyday", &[], &[server])]);
    let bound = [("idle", "everyday")];
    let following = Following::start(&fake, &bound, Some(everyday("mail"))).await;
    fake.received(COMMAND, 1).await;
    apply(&following.store, &everyday("wiki"));
    let settling = following.tools.settle(&following.client, &following.store);
    settling.await.unwrap();
    following.apply(everyday("news"));
    until("the last set".to_owned(), || {
        pushed(&fake).last().unwrap().1 == json!({"news": true})
    })
    .await;
    let sent = pushed(&fake).into_iter().map(|(_, servers)| servers);
    let each_once = ["mail", "wiki", "news"].map(|server| json!({server: true}));
    assert_eq!(sent.collect::<Vec<_>>(), each_once);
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
async fn an_event_t3_labels_older_than_it_is_still_brings_what_the_thread_does_now() {
    let on = |server: &str| json!({"mcpServers": {server: true}});
    let state = std::sync::Mutex::new((String::new(), 0));
    let fake = Fake::start(move |tag, _, id| {
        let (follower, sent) = &mut *state.lock().unwrap();
        let ended = row("ended", on("mail"), Value::Null);
        let changed = row("changed", json!({}), Value::Null);
        let started = row("started", on("wiki"), json!("run-2"));
        match tag {
            SHELL if *sent >= 3 => {
                let now = listed(vec![ended, changed, started]);
                return vec![chunk(id, vec![at(20, now)])];
            }
            SHELL => {
                let first = follower.is_empty();
                if first {
                    id.clone_into(follower);
                }
                let idle = ["changed", "gone", "started"];
                let mut before = idle.map(|id| row(id, on("mail"), Value::Null)).to_vec();
                before.push(row("ended", on("mail"), json!("run-1")));
                return vec![chunk(
                    id,
                    vec![at(if first { 1 } else { 5 }, listed(before))],
                )];
            }
            COMMAND => *sent += 1,
            _ => return vec![ok(id, json!({"threads": []}))],
        }
        let sequence = *sent + if *sent > 3 { 20 } else { 5 };
        let mut answer = vec![ok(id, json!({"sequence": sequence}))];
        if *sent == 3 {
            let gone = json!({"kind": "thread.removed", "location": "active", "threadId": "gone"});
            let late = [updated(ended), updated(changed), updated(started), gone];
            let late = late.map(|item| at(4, item)).to_vec();
            answer.push(chunk(follower, late));
        }
        answer
    })
    .await;
    let everyday = |server| sets(None, &[("everyday", &[], &[server])]);
    let bound = ["changed", "ended", "gone", "started"].map(|thread| (thread, "everyday"));
    let following = Following::start(&fake, &bound, Some(everyday("mail"))).await;
    fake.received(SHELL, 1).await;
    apply(&following.store, &everyday("wiki"));
    let settling = following.tools.settle(&following.client, &following.store);
    settling.await.unwrap();
    fake.received(COMMAND, 5).await;
    following.apply(everyday("news"));
    let news = || {
        let sent = pushed(&fake).into_iter();
        sent.filter(|(_, on)| on["news"] == true).count()
    };
    until("the edited set".to_owned(), || news() == 2).await;
    let sent: Vec<_> = pushed(&fake).into_iter().map(|(id, _)| id).collect();
    assert_eq!(sent[..3], ["changed", "gone", "started"]);
    assert_eq!(sent[3..], ["changed", "ended", "changed", "ended"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_snapshot_of_only_repository_identities_keeps_the_threads_known() {
    let fake = Fake::start(answering(vec![row("idle", json!({}), Value::Null)])).await;
    let everyday = |server| sets(None, &[("everyday", &[], &[server])]);
    let bound = [("idle", "everyday")];
    let following = Following::start(&fake, &bound, Some(everyday("mail"))).await;
    fake.received(COMMAND, 1).await;
    let mut identities = listed(vec![]);
    identities["resolvedRepositoryIdentityRoots"] = json!(["/repo"]);
    let later = updated(row("later", json!({}), Value::Null));
    fake.push(SHELL, vec![identities, later]);
    thread_sets::set(&following.store.db(), "later", Some(&to("everyday"))).unwrap();
    following.tools.wake();
    fake.received(COMMAND, 2).await;
    following.apply(everyday("wiki"));
    until("both threads have the edited set".to_owned(), || {
        let wiki = pushed(&fake)
            .into_iter()
            .filter(|(_, on)| on["wiki"] == true);
        wiki.count() == 2
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_set_brings_its_new_servers_along_before_t3_has_taken_them() {
    let own = json!({"enabled": false, "transport": {"type": "http", "url": "https://own"}});
    let settings = json!({"mcpServers": {"own": own}});
    let reads = AtomicUsize::default();
    let docs = json!({"mcpServers": {"docs": true}});
    let fake = Fake::start(move |tag, _, id| match tag {
        SHELL => vec![chunk(
            id,
            vec![listed(vec![row("idle", docs.clone(), Value::Null)])],
        )],
        "server.getSettings" if reads.fetch_add(1, Ordering::SeqCst) > 0 => Vec::new(),
        "server.getSettings" => vec![ok(id, settings.clone())],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let (dir, store) = opened();
    apply(&store, &sets(None, &[("everyday", &[], &["docs"])]));
    thread_sets::set(&store.db(), "idle", Some(&to("everyday"))).unwrap();
    let mut blocks = Blocks::default();
    for server in ["mail", "own", "wiki"] {
        crate::config::apply(&mut blocks, command_server(server, "mcp", &[]));
    }
    let mut next = sets(None, &[("everyday", &[], &["mail", "own", "wiki"])]);
    next.sets[0].tools = [("mail".to_owned(), ToolChoice::ReadOnly)].into();
    let (client, homes) = (fake.client().await, Homes::under(&dir.join("meta")));
    let (tools, threads, north) = (Tools::default(), ThreadSets::default(), north());
    let applying = tools.apply(&store, &homes, &client, |placed| {
        let written = |_: &Blocks| Ok(());
        store.apply_placed(
            &north,
            &blocks,
            Some(&next),
            &Choices::default(),
            written,
            placed,
        )
    });
    let between = async {
        fake.received("server.getSettings", 2).await;
        threads.settle(&client, &store).await.unwrap();
    };
    tokio::select! {
        _ = applying => panic!("T3 has not answered yet"),
        () = between => {}
    }
    let given = json!({"mail": true, "mail#read-only": true, "wiki": true});
    assert_eq!(pushed(&fake), [("idle".to_owned(), given)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_never_turns_on_what_a_person_added_to_t3_or_switched_off_there() {
    let own = json!({"enabled": false, "transport": {"type": "http", "url": "https://own"}});
    let settings = json!({
        "mcpServers": {"docs": own},
        "projectSettingsOverrides": {"p": {"mcpServers": {"mail": own, "wiki": {"enabled": true}}}},
        "disabledSkills": ["Review"],
    });
    let fake = Fake::start(move |tag, _, id| match tag {
        SHELL => vec![chunk(
            id,
            vec![listed(vec![row("idle", json!({}), Value::Null)])],
        )],
        "server.getSettings" => vec![ok(id, settings.clone())],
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
        skills: ["draw", "liquid-apps"]
            .map(|name| (name.to_owned(), draw.clone().into()))
            .into(),
        ..Default::default()
    };
    let managed = Managed {
        servers: ["mail".to_owned(), "wiki".to_owned()].into(),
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
    let hiring = studio.set("hiring", &[("beta", ToolChoice::All)]);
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
        (bound.set.clone(), offered.choice(&bound, "beta"))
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
    assert_eq!(on("left"), (hiring.clone(), Some(ToolChoice::All)));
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
        assumed: false,
        workspace: workspace.to_owned(),
        given: false,
        set: set.map(str::to_owned),
        changes: changes(&[], &[("beta", true)]),
        ceilings: Ceilings::default(),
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
