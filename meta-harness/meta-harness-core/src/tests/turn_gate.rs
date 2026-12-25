use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use super::fake_t3::{Fake, chunk, fail, ok};
use super::thread::{follow_answering, projection};
use super::thread_sets::{
    BUSY, COMMAND, Following, MADE, SHELL, apply, bring, changes, listed, none, north, opened,
    pushed, row, sets, to,
};
use super::within;
use crate::api::{HostCall, ThreadCall};
use crate::service::calls::{Begins, in_thread, on_host};
use crate::service::sets::ThreadSets;
use crate::store::Store;
use crate::thread_sets;
use crate::{SetChoice, Sets, ToolChanges, ToolChoice};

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

fn failed(id: &str, message: &str) -> Message {
    fail(id, json!([{"_tag": "Fail", "error": {"message": message}}]))
}

fn refused(id: &str) -> Message {
    failed(id, BUSY)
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
    assert_eq!(given, [json!({"wiki": true}), none()]);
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
    let mark = |choice: &ToolChoice| {
        format!(
            "mail#{}",
            crate::config::server_tools::mark(choice).unwrap()
        )
    };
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

#[tokio::test(flavor = "multi_thread")]
async fn a_push_t3_has_not_answered_counts_as_tools_the_thread_may_hold() {
    let fake = silent(vec![row("own", on(&["wiki"]), Value::Null)]).await;
    let (_dir, store) = opened();
    apply(&store, &everyday(&[], &["mail", "wiki"]));
    bind(&store, "own");
    let soon = Duration::from_millis(50);
    let (threads, client) = (ThreadSets::waiting(soon, soon), fake.client().await);
    let meanwhile = async {
        fake.received(COMMAND, 1).await;
        apply(&store, &everyday(&[], &["wiki"]));
        threads.before_turn(&client, &store, "own").await
    };
    let (settled, turn) = tokio::join!(threads.settle(&client, &store), meanwhile);
    assert_eq!(settled, Ok(()));
    assert!(turn.unwrap_err().contains("in time"));
    let given: Vec<_> = pushed(&fake).into_iter().map(|(_, on)| on).collect();
    let (both, wiki) = (json!({"mail": true, "wiki": true}), json!({"wiki": true}));
    assert_eq!(given, [both, wiki]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_settles_a_lost_answer_only_with_a_fresh_list() {
    let held = Arc::new(Mutex::new(on(&["wiki"])));
    let own = held.clone();
    let fake = Fake::start(move |tag, sent, id| {
        let mut own = own.lock().unwrap();
        if tag == SHELL {
            return vec![chunk(
                id,
                vec![listed(vec![row("own", own.clone(), Value::Null)])],
            )];
        }
        if *own == on(&["wiki"]) {
            *own = sent["toolOverrides"].clone();
            return Vec::new();
        }
        vec![refused(id)]
    })
    .await;
    let (_dir, store) = opened();
    apply(&store, &everyday(&[], &["mail", "wiki"]));
    bind(&store, "own");
    let soon = Duration::from_millis(50);
    let (threads, client) = (ThreadSets::waiting(soon, soon), fake.client().await);
    threads.settle(&client, &store).await.unwrap();
    for next in ["docs", "wiki"] {
        apply(&store, &everyday(&[], &[next]));
        let turn = threads.before_turn(&client, &store, "own").await;
        assert!(turn.expect_err(next).ends_with(BUSY));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_switch_whose_answer_is_lost_is_taken_back_before_the_next_turn() {
    let answers = Arc::new(AtomicBool::new(false));
    let answering = answers.clone();
    let shown = vec![row("thread-1", on(&["wiki"]), Value::Null)];
    let (fake, thread) = follow_answering(projection(json!({})), 1, move |tag, _, id| match tag {
        SHELL => vec![chunk(id, vec![listed(shown.clone())])],
        _ if answering.load(Ordering::SeqCst) => vec![ok(id, json!({}))],
        _ => Vec::new(),
    })
    .await;
    let (_dir, store) = opened();
    let two = [
        ("everyday", &[] as &[&str], &["wiki"] as &[&str]),
        ("hiring", &[], &["mail", "wiki"]),
    ];
    apply(&store, &sets(None, &two));
    bind(&store, thread.id());
    let soon = Duration::from_millis(50);
    let (threads, client) = (ThreadSets::waiting(soon, soon), &thread.client);
    threads.settle(client, &store).await.unwrap();
    let hiring = SetChoice::Id("hiring".to_owned());
    let (none, turned) = (ToolChanges::default(), Default::default());
    let switched = threads.switch(&store, &thread, &hiring, none, &turned);
    assert!(switched.await.unwrap_err().contains("in time"));
    let early = threads.before_turn(client, &store, thread.id()).await;
    assert!(early.unwrap_err().contains("in time"));
    answers.store(true, Ordering::SeqCst);
    let turn = threads.before_turn(client, &store, thread.id());
    assert_eq!(within("the turn after the switch", turn).await, Ok(()));
    let last = pushed(&fake).pop().unwrap().1;
    assert_eq!(last, json!({"wiki": true}));
}

#[derive(Default)]
struct Slow {
    held: Value,
    waiting: Vec<(String, Value)>,
    busy: bool,
    sequence: u64,
    dice: u64,
    next: Option<Sets>,
}

impl Slow {
    fn roll(&mut self, sides: u64) -> u64 {
        self.dice ^= self.dice << 13;
        self.dice ^= self.dice >> 7;
        self.dice ^= self.dice << 17;
        self.dice % sides
    }

    fn take(&mut self) -> Vec<Message> {
        let waiting = std::mem::take(&mut self.waiting);
        let answers = waiting.into_iter().map(|(id, tools)| {
            if self.busy {
                return refused(&id);
            }
            self.sequence += 1;
            self.held = tools;
            ok(&id, json!({"sequence": self.sequence}))
        });
        answers.collect()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn no_order_of_changes_and_late_answers_starts_a_turn_with_lost_tools() {
    let every: [&[&str]; 5] = [
        &[],
        &["wiki"],
        &["mail"],
        &["mail", "wiki"],
        &["docs", "mail"],
    ];
    let mut started = 0;
    for seed in 1..=60_u64 {
        let slow = Slow {
            held: on(&["wiki"]),
            dice: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15),
            ..Slow::default()
        };
        let slow = Arc::new(Mutex::new(slow));
        let (_dir, store) = opened();
        let store = Arc::new(store);
        apply(&store, &everyday(&[], &["wiki"]));
        bind(&store, "own");
        let (t3, kept) = (slow.clone(), store.clone());
        let fake = Fake::start(move |tag, payload, id| {
            let mut t3 = t3.lock().unwrap();
            if tag == SHELL {
                let run = if t3.busy { json!("run-1") } else { Value::Null };
                let mut item = listed(vec![row("own", t3.held.clone(), run)]);
                item["snapshot"]["snapshotSequence"] = t3.sequence.into();
                return vec![chunk(id, vec![item])];
            }
            if let Some(next) = t3.next.take() {
                apply(&kept, &next);
            }
            let tools = payload["toolOverrides"].clone();
            t3.waiting.push((id.to_owned(), tools));
            match t3.roll(4) {
                0 => Vec::new(),
                1 => {
                    t3.take();
                    Vec::new()
                }
                2 => {
                    t3.take();
                    vec![failed(id, "T3 closed the connection")]
                }
                _ => t3.take(),
            }
        })
        .await;
        let client = fake.client().await;
        let threads = ThreadSets::waiting(Duration::from_millis(15), Duration::ZERO);
        let change = |t3: &mut Slow| everyday(&[], every[t3.roll(5) as usize]);
        for step in 0..12 {
            let act = {
                let mut t3 = slow.lock().unwrap();
                if t3.roll(3) == 0 {
                    let next = change(&mut t3);
                    t3.next = Some(next);
                }
                t3.roll(6)
            };
            match act {
                0 | 1 => {
                    let next = change(&mut slow.lock().unwrap());
                    apply(&store, &next);
                    threads.wake();
                }
                2 => drop(threads.settle(&client, &store).await),
                3 => {
                    let late = slow.lock().unwrap().take();
                    late.into_iter().for_each(|answer| fake.answer(answer));
                }
                4 => {
                    let mut t3 = slow.lock().unwrap();
                    t3.busy = !t3.busy;
                }
                _ => {
                    let turn = threads.before_turn(&client, &store, "own").await;
                    let mut t3 = slow.lock().unwrap();
                    t3.take();
                    let (offered, bound) = store.offered_to("own").unwrap();
                    let wanted = offered.tools(&bound.unwrap());
                    let held = thread_sets::from_t3(&t3.held);
                    let lost = held.may_lose(&wanted, true);
                    let what = format!("seed {seed}, step {step}: {held:?} for {wanted:?}");
                    assert!(turn.is_err() || !lost, "{what}");
                    started += usize::from(turn.is_ok());
                }
            }
        }
        slow.lock().unwrap().busy = false;
        slow.lock().unwrap().next = None;
        let mut turns = 0;
        while threads.before_turn(&client, &store, "own").await.is_err() {
            turns += 1;
            assert!(turns < 60, "seed {seed}: the thread never starts again");
        }
    }
    assert!(started > 60, "{started} turns started");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_first_set_reaches_a_thread_from_before_also_when_it_gives_nothing() {
    let fake = silent(vec![row("own", json!({}), Value::Null)]).await;
    let following = Following::start(&fake, &[], None).await;
    fake.received(SHELL, 1).await;
    apply(&following.store, &sets(None, &[]));
    let answered = async {
        fake.received(COMMAND, 1).await;
        fake.answer(ok(&fake.request_id(COMMAND), json!({})));
    };
    let (turn, ()) = tokio::join!(following.turn("own"), answered);
    assert_eq!(turn, Ok(()));
    let given = pushed(&fake).pop().unwrap().1;
    assert_eq!(given, none(), "T3 ends no session for equal switches");
    assert_eq!(following.turn("own").await, Ok(()));
    assert_eq!(pushed(&fake).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_that_starts_a_turn_is_checked_like_a_message() {
    let asked = |id: &str, kind: &str| {
        json!({"id": id, "status": "pending", "kind": "user_input",
            "responseCapability": {"type": kind}})
    };
    let shown = projection(json!({
        "runtimeRequests": [asked("running", "live"), asked("ended", "message")],
    }));
    let own = row("thread-1", on(&["mail", "wiki"]), Value::Null);
    let (fake, thread) = follow_answering(shown, 1, move |tag, _, id| match tag {
        SHELL => vec![chunk(id, vec![listed(vec![own.clone()])])],
        COMMAND => vec![refused(id)],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let answer = |request: &str| ThreadCall::Answer {
        request: request.to_owned(),
        answers: Vec::new(),
    };
    let turn = Begins::Turn(thread.id());
    let cases = [
        (answer("running"), Begins::Nothing),
        (answer("ended"), Begins::Answer(thread.id())),
        (answer("not listed"), Begins::Answer(thread.id())),
        (ThreadCall::LinkDecline("card".to_owned()), turn),
        (ThreadCall::Dismiss("ended".to_owned()), Begins::Nothing),
    ];
    for (call, begins) in &cases {
        assert_eq!(in_thread(&thread, call), *begins);
    }

    let (_dir, store) = opened();
    apply(&store, &everyday(&[], &["mail"]));
    bind(&store, thread.id());
    let threads = ThreadSets::default();
    let answered = threads.before_answer(&thread.client, &store, thread.id());
    let refusal = within("the refusal", answered).await.unwrap_err();
    assert!(refusal.contains("Dismiss the question"), "{refusal}");
    assert!(refusal.ends_with(BUSY), "{refusal}");
    assert_eq!(pushed(&fake).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_workflow_waits_for_every_thread_here_that_it_or_a_parent_used() {
    let run = HostCall::ResumeWorkflow("child".to_owned());
    assert_eq!(on_host(&run), Begins::Workflow("child"));
    let elsewhere = json!({"name": "far", "threadId": "own", "environmentId": "e2"});
    let step = json!({"name": "draft", "threadId": "own", "environmentId": null});
    let asks = json!({"name": "ship", "thread": step});
    let cases = [
        (json!({"steps": [step]}), Value::Null, Some("draft")),
        (json!({"questions": [asks]}), Value::Null, Some("ship")),
        (Value::Null, json!({"steps": [step]}), Some("draft")),
        (json!({"steps": [elsewhere]}), Value::Null, None),
    ];
    for (child, parent, named) in cases {
        let fake = Fake::start(move |tag, sent, id| match tag {
            SHELL => {
                let own = row("own", on(&["mail", "wiki"]), json!("run-1"));
                vec![chunk(id, vec![listed(vec![own])])]
            }
            "workflows.get" => {
                let (mut detail, above) = match sent["runId"] == "child" {
                    true => (child.clone(), json!("parent")),
                    false => (parent.clone(), Value::Null),
                };
                detail["run"] = json!({"parentRunId": above});
                vec![ok(id, detail)]
            }
            _ => vec![refused(id)],
        })
        .await;
        let (_dir, store) = opened();
        apply(&store, &everyday(&[], &["mail"]));
        bind(&store, "own");
        let (threads, client) = (ThreadSets::default(), fake.client().await);
        let goes_on = threads.before_workflow(&client, &store, "child");
        let goes_on = within("the workflow's threads", goes_on).await;
        match named {
            Some(step) => {
                let refusal = goes_on.unwrap_err();
                assert!(refusal.contains(&format!("“{step}”")), "{refusal}");
                assert!(refusal.ends_with(BUSY), "{refusal}");
            }
            None => assert_eq!(goes_on, Ok(())),
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_launches_with_the_tools_of_the_moment_or_not_at_all() {
    const LAUNCH: &str = "orchestration.launchThread";
    for (left, busy) in [(true, false), (true, true), (false, false), (false, true)] {
        let (_dir, store) = opened();
        let store = Arc::new(store);
        apply(&store, &everyday(&[], &["mail", "wiki"]));
        bind(&store, "thread-1");
        let held = Arc::new(Mutex::new(on(&["mail", "wiki"])));
        let (kept, own) = (store.clone(), held.clone());
        let (fake, thread) = follow_answering(projection(json!({})), 1, move |tag, sent, id| {
            let mut own = own.lock().unwrap();
            match (tag, sent["type"].as_str()) {
                (SHELL, _) => {
                    let row = row("thread-1", own.clone(), Value::Null);
                    return vec![chunk(id, vec![listed(vec![row])])];
                }
                (COMMAND, Some("thread.create" | "thread.runtime-mode.set")) => {
                    apply(&kept, &everyday(&[], &["mail"]));
                }
                (COMMAND, Some("thread.tool-overrides.set")) if busy => return vec![refused(id)],
                (COMMAND, Some("thread.tool-overrides.set")) => {
                    *own = sent["toolOverrides"].clone();
                }
                _ => {}
            }
            vec![ok(id, json!({}))]
        })
        .await;
        let project = crate::Project {
            client: thread.client.clone(),
            id: "p".to_owned(),
            root: "/repo".to_owned(),
        };
        let using = project.client.using("scripted").await.unwrap();
        let start = serde_json::from_value(json!({
            "text": "Go", "workspace": "Checkout", "permissions": "Auto", "message_id": null,
            "model": {"instance": "scripted", "model": "scripted", "options": []},
        }))
        .unwrap();
        let threads = ThreadSets::default();
        let left = left.then_some(thread);
        let launch = threads.begin(&store, &project, using, "thread-1", left, start);
        let launched = within("the launch", launch).await;
        let launches = fake.payloads(LAUNCH).len();
        if busy {
            assert!(launched.unwrap_err().ends_with(BUSY));
            assert_eq!(launches, 0);
        } else {
            launched.unwrap();
            assert_eq!(launches, 1);
            let held = thread_sets::from_t3(&held.lock().unwrap());
            assert_eq!(held.servers, changes(&[], &[("mail", true)]).servers);
        }
    }
}
