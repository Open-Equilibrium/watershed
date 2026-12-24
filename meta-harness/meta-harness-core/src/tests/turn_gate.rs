use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use super::fake_t3::{Fake, chunk, fail, ok};
use super::thread_sets::{
    BUSY, COMMAND, Following, MADE, SHELL, apply, bring, changes, listed, north, opened, pushed,
    row, sets, to,
};
use super::within;
use crate::service::sets::ThreadSets;
use crate::store::Store;
use crate::thread_sets;
use crate::{Sets, ToolChanges, ToolChoice};

fn everyday(skills: &[&str], servers: &[&str]) -> Sets {
    sets(None, &[("everyday", skills, servers)])
}

fn limited(choice: ToolChoice) -> Sets {
    let mut sets = everyday(&[], &["mail"]);
    sets.sets[0].tools = [("mail".to_owned(), choice)].into();
    sets
}

fn selected(tools: &[&str]) -> ToolChoice {
    ToolChoice::Selected(
        tools
            .iter()
            .map(|tool| ((*tool).to_owned(), true))
            .collect(),
    )
}

fn bind(store: &Store, thread: &str) {
    thread_sets::set(&store.db(), thread, Some(&to("everyday"))).unwrap();
}

fn on(servers: &[&str]) -> Value {
    let servers: serde_json::Map<_, _> = servers
        .iter()
        .map(|server| ((*server).to_owned(), json!(true)))
        .collect();
    json!({"mcpServers": servers})
}

fn refused(id: &str) -> Message {
    fail(id, json!([{"_tag": "Fail", "error": {"message": BUSY}}]))
}

async fn silent(threads: Vec<Value>) -> Fake {
    Fake::start(move |tag, _, id| match tag {
        SHELL => vec![chunk(id, vec![listed(threads.clone())])],
        _ => Vec::new(),
    })
    .await
}

impl Following {
    async fn turn(&self, thread: &str) -> Result<(), String> {
        let turn = self.tools.before_turn(&self.client, &self.store, thread);
        within("the answer before a turn", turn).await
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_starts_no_turn_with_tools_it_lost_while_it_worked() {
    let mut limit = everyday(&["notes"], &["mail"]);
    limit.sets[0].tools = [("mail".to_owned(), ToolChoice::ReadOnly)].into();
    let own = json!({"mcpServers": {"mail": true}, "skills": {"notes": true}});
    let reading = json!({"mail": true, "mail#read-only": true});
    let bound = |store: &Store| bind(store, "moved");
    let arrived = |store: &Store| bring(store, &north().workspace, None, &["mail"]);
    let notes = json!({"notes": true});
    type Case<'a> = (&'a str, &'a dyn Fn(&Store), Sets, Value, Value);
    let cases: [Case; 4] = [
        ("a limit", &bound, limit, reading, notes.clone()),
        (
            "a removed server",
            &bound,
            everyday(&["notes"], &[]),
            json!({}),
            notes.clone(),
        ),
        (
            "a removed Skill",
            &bound,
            everyday(&[], &["mail"]),
            json!({"mail": true}),
            json!({}),
        ),
        (
            "a move that brings a limit",
            &arrived,
            everyday(&["notes"], &["mail"]),
            json!({}),
            notes,
        ),
    ];
    for (what, bind, next, servers, skills) in cases {
        let works = Arc::new(AtomicBool::new(true));
        let working = works.clone();
        let threads = vec![row("moved", own.clone(), json!("run-1"))];
        let fake = Fake::start(move |tag, _, id| match tag {
            SHELL => vec![chunk(id, vec![listed(threads.clone())])],
            _ if working.load(Ordering::SeqCst) => vec![refused(id)],
            _ => vec![ok(id, json!({}))],
        })
        .await;
        let first = everyday(&["notes"], &["mail"]);
        let following = Following::start(&fake, &[], Some(first)).await;
        bind(&following.store);
        apply(&following.store, &next);
        let early = following.turn("moved").await.expect_err(what);
        assert!(early.ends_with(BUSY), "{what}: {early}");
        works.store(false, Ordering::SeqCst);
        assert_eq!(following.turn("moved").await, Ok(()), "{what}");
        let given = fake.payloads(COMMAND).pop().unwrap()["toolOverrides"].clone();
        let wanted = json!({"mcpServers": servers, "skills": skills});
        assert_eq!(given, wanted, "{what}");
        let sent = fake.payloads(COMMAND).len();
        assert_eq!(following.turn("moved").await, Ok(()), "{what}");
        assert_eq!(fake.payloads(COMMAND).len(), sent, "{what}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_turn_of_a_thread_that_loses_nothing_never_waits_for_t3() {
    let busy = |thread: &str| row(thread, on(&["mail"]), json!("run-1"));
    let fake = silent(vec![
        row("slow", on(&["wiki"]), Value::Null),
        busy("same"),
        busy("gains"),
    ])
    .await;
    let bound = ["slow", "same"].map(|thread| (thread, "everyday"));
    let following = Following::start(&fake, &bound, Some(everyday(&[], &["mail"]))).await;
    fake.received(COMMAND, 1).await;
    assert_eq!(following.turn("same").await, Ok(()));
    bind(&following.store, "gains");
    apply(&following.store, &everyday(&["notes"], &["mail", "wiki"]));
    assert_eq!(following.turn("gains").await, Ok(()));
    assert_eq!(pushed(&fake).len(), 1);

    let (_dir, store) = opened();
    let (alone, client) = (ThreadSets::default(), &following.client);
    let asked = fake.payloads(SHELL).len();
    let turn = alone.before_turn(client, &store, "new");
    assert_eq!(within("a turn without sets", turn).await, Ok(()));
    assert_eq!(fake.payloads(SHELL).len(), asked);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_turn_does_not_wait_until_t3_says_who_made_another_thread() {
    let fake = silent(vec![
        row("child", on(&["mail"]), Value::Null),
        row("own", on(&["docs"]), json!("run-1")),
    ])
    .await;
    let mut two = sets(
        None,
        &[("everyday", &[], &["docs"]), ("hiring", &[], &["mail"])],
    );
    two.sets[1].tools = [("mail".to_owned(), ToolChoice::ReadOnly)].into();
    let following = Following::start(&fake, &[("own", "everyday")], Some(two)).await;
    fake.received(MADE, 1).await;
    assert_eq!(following.turn("own").await, Ok(()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_turn_that_t3_leaves_waiting_ends_with_a_reason() {
    let fake = silent(vec![row("own", on(&["mail"]), json!("run-1"))]).await;
    let (_dir, store) = opened();
    apply(&store, &everyday(&[], &[]));
    bind(&store, "own");
    let soon = Duration::from_millis(50);
    let (threads, client) = (ThreadSets::waiting(soon, soon), fake.client().await);
    let turn = threads.before_turn(&client, &store, "own");
    let slow = within("the bounded turn", turn).await.unwrap_err();
    assert!(slow.contains("in time"), "{slow}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_limit_stored_while_t3_takes_the_last_one_reaches_t3_before_the_turn_in_order() {
    let open = Arc::new(AtomicUsize::new(0));
    let most = Arc::new(AtomicUsize::new(0));
    let (opening, seen) = (open.clone(), most.clone());
    let own = json!({"mcpServers": {"mail": true, "wiki": true}});
    let threads = vec![row("own", own, json!("run-1"))];
    let fake = Fake::start(move |tag, _, id| match tag {
        SHELL => vec![chunk(id, vec![listed(threads.clone())])],
        _ => {
            seen.fetch_max(opening.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            Vec::new()
        }
    })
    .await;
    let bound = [("own", "everyday")];
    let first = everyday(&[], &["mail", "wiki"]);
    let following = Following::start(&fake, &bound, Some(first)).await;
    let answered = |nth: usize| {
        let (fake, open) = (&fake, open.clone());
        async move {
            fake.received(COMMAND, nth).await;
            open.fetch_sub(1, Ordering::SeqCst);
            fake.answer(ok(&fake.request_id(COMMAND), json!({})));
        }
    };
    apply(&following.store, &everyday(&[], &["wiki"]));
    let later = async {
        fake.received(COMMAND, 1).await;
        apply(&following.store, &everyday(&[], &[]));
        let second = following.turn("own");
        let (second, ()) = tokio::join!(second, async {
            answered(1).await;
            answered(2).await;
        });
        second
    };
    let (first, second) = tokio::join!(following.turn("own"), later);
    assert_eq!((first, second), (Ok(()), Ok(())));
    let given: Vec<_> = pushed(&fake).into_iter().map(|(_, on)| on).collect();
    assert_eq!(given, [json!({"wiki": true}), json!({})]);
    assert_eq!(most.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_loss_that_ends_while_t3_refuses_it_lets_the_turn_start() {
    let fake = silent(vec![row("own", on(&["mail"]), json!("run-1"))]).await;
    let bound = [("own", "everyday")];
    let following = Following::start(&fake, &bound, Some(everyday(&[], &["mail"]))).await;
    for (next, starts) in [
        (everyday(&[], &["mail"]), true),
        (limited(ToolChoice::ReadOnly), false),
    ] {
        apply(&following.store, &everyday(&[], &[]));
        let asked = fake.payloads(COMMAND).len();
        let meanwhile = async {
            fake.received(COMMAND, asked + 1).await;
            apply(&following.store, &next);
            fake.answer(refused(&fake.request_id(COMMAND)));
        };
        let (turn, ()) = tokio::join!(following.turn("own"), meanwhile);
        assert_eq!(turn.is_ok(), starts, "{turn:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_that_follows_another_needs_nothing_from_t3_when_it_began_with_its_tools() {
    let reading = on(&["mail", "mail#read-only"]);
    let fake = silent(vec![row("next", reading, json!("run-1"))]).await;
    let following = Following::start(&fake, &[], Some(limited(ToolChoice::ReadOnly))).await;
    fake.received(SHELL, 1).await;
    following
        .tools
        .settle(&following.client, &following.store)
        .await
        .unwrap();
    bind(&following.store, "next");
    assert_eq!(following.turn("next").await, Ok(()));
    assert!(pushed(&fake).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_first_capability_set_of_a_host_counts_as_a_loss_in_a_thread_from_before() {
    let threads = vec![row("own", json!({}), json!("run-1"))];
    let fake = Fake::start(move |tag, _, id| match tag {
        SHELL => vec![chunk(id, vec![listed(threads.clone())])],
        _ => vec![refused(id)],
    })
    .await;
    let following = Following::start(&fake, &[], None).await;
    fake.received(SHELL, 1).await;
    assert_eq!(following.turn("own").await, Ok(()));
    let first: &[(&str, &[&str], &[&str])] = &[("everyday", &[], &["mail"])];
    apply(&following.store, &sets(Some("everyday"), first));
    assert!(following.turn("own").await.is_err());
}

#[test]
fn only_access_that_goes_beyond_the_new_tools_holds_a_turn_back() {
    let mark = |choice: &ToolChoice| format!("mail#{}", choice.mark().unwrap());
    let on = |names: &[&str]| -> ToolChanges {
        let names: Vec<_> = names.iter().map(|name| (*name, true)).collect();
        changes(&[], &names)
    };
    let one = mark(&selected(&["send"]));
    let two = mark(&selected(&["send", "find"]));
    let (whole, reading) = (on(&["mail"]), on(&["mail", "mail#read-only"]));
    let (one, two) = (on(&["mail", &one]), on(&["mail", &two]));
    let direct = on(&["m1", "mail#direct:m1"]);
    let off = changes(&[], &[("mail", false), ("wiki", false)]);
    let lifted = changes(&[], &[("mail", true), ("wiki", false)]);
    let skill = |on| changes(&[("draw", on)], &[("mail", true)]);
    let nothing = ToolChanges::default();
    for (what, now, next, sets, loses) in [
        ("nothing changes", &nothing, &nothing, true, false),
        ("read-only becomes all", &reading, &whole, true, false),
        ("one more tool", &one, &two, true, false),
        ("the relay refuses the tool", &two, &one, true, false),
        ("the relay refuses it all", &one, &reading, true, false),
        ("another entry, same access", &whole, &direct, true, false),
        ("back to the first entry", &direct, &whole, true, false),
        ("a limit", &whole, &reading, true, true),
        ("a limit on the other entry", &direct, &reading, true, true),
        ("a limited server goes", &reading, &nothing, true, true),
        ("a server goes", &whole, &nothing, true, true),
        ("the sets go", &whole, &nothing, false, false),
        ("the first set comes", &nothing, &whole, true, true),
        ("a set comes to confined tools", &off, &whole, true, true),
        ("a person lifts one limit", &off, &lifted, false, false),
        ("all is switched off", &nothing, &off, false, true),
        ("one is switched off again", &lifted, &off, false, true),
        ("a Skill comes", &whole, &skill(true), true, false),
        ("a Skill goes", &skill(true), &whole, true, true),
        (
            "a Skill is switched off",
            &whole,
            &skill(false),
            false,
            true,
        ),
    ] {
        assert_eq!(now.may_lose(next, sets), loses, "{what}");
    }
}
