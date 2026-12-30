use super::dispatch_tests::session;
use super::*;
use crate::agents::{self as records, AgentChangeKind, Unreverted};
use crate::api::AgentsCall;
use crate::harness::fake_t3::{Fake, chunk, fail, ok};
use crate::harness::{SUBSCRIBE, projection};
use crate::routines;
use crate::tests::Dir;
use crate::{Agent, AgentChange, ArrivedChoice, ArrivedRoutine, Permissions};

const CREATED: &str = "2026-01-01T00:00:00.000Z";
const GONE: &str = "This routine is no longer available.";
const CHANGED: &str = "This routine changed. Check it again.";

pub(super) struct Scene {
    home: Dir,
    pub(super) fake: Fake,
    pub(super) session: Session,
    pub(super) agent: Agent,
    pub(super) tasks: Arc<std::sync::Mutex<Vec<Value>>>,
    pub(super) there: Arc<std::sync::Mutex<Option<Value>>>,
    pub(super) mode: Arc<std::sync::Mutex<&'static str>>,
    lost: Arc<std::sync::Mutex<Vec<bool>>>,
}

pub(super) fn feeds() -> Value {
    json!({
        "id":"feeds", "createdAt":CREATED, "title":"Feeds", "prompt":"Read the feeds.",
        "enabled":true, "schedule":{"type":"interval","everyMs":3600000}, "threadId":"thread-1",
        "threadMode":"continue", "runtimeMode":"full-access", "projectId":"project-1",
        "sendMode":"queue"
    })
}

pub(super) async fn scene(permissions: Permissions) -> Scene {
    let home = Dir::new();
    let tasks = Arc::new(std::sync::Mutex::new(vec![feeds()]));
    let listed = tasks.clone();
    let there = Arc::new(std::sync::Mutex::new(Some(json!({}))));
    let threads = there.clone();
    let lost = Arc::new(std::sync::Mutex::new(Vec::<bool>::new()));
    let (losing, switched) = (lost.clone(), tasks.clone());
    let mode = Arc::new(std::sync::Mutex::new("full-access"));
    let held = mode.clone();
    let thread = move || {
        let live = json!({"id":"live", "responseCapability":{"type":"live"}});
        let mut projection = projection(json!({"runtimeRequests":[live]}));
        projection["thread"]["runtimeMode"] = json!(*crate::util::lock(&held));
        projection
    };
    let fake = Fake::start(move |tag, _, id| match tag {
        "scheduledTasks.setEnabled" if !crate::util::lock(&losing).is_empty() => {
            if crate::util::lock(&losing).remove(0) {
                crate::util::lock(&switched)[0]["enabled"] = json!(true);
            }
            vec![fail(
                id,
                json!([{"_tag":"Fail", "error":{"message":"lost"}}]),
            )]
        }
        "orchestration.getThreadProjection" => vec![ok(id, thread())],
        SUBSCRIBE => {
            let snapshot = json!({"kind":"snapshot", "snapshotSequence":1, "projection":thread()});
            vec![chunk(id, vec![snapshot])]
        }
        "workflows.get" => {
            let steps = json!([{"name":"Build", "threadId":"thread-1"}]);
            vec![ok(id, json!({"run":{}, "steps":steps, "questions":[]}))]
        }
        "orchestration.subscribeShell" => {
            let threads = json!({"snapshot":{"projects":[],"threads":[]}});
            vec![chunk(id, vec![threads])]
        }
        "scheduledTasks.subscribe" => {
            let tasks = crate::util::lock(&listed).clone();
            vec![chunk(id, vec![json!({"tasks":tasks})])]
        }
        "orchestration.getThreadLinkMetadata" => {
            let threads = crate::util::lock(&threads).clone();
            threads.into_iter().map(|threads| ok(id, threads)).collect()
        }
        "scheduledTasks.setEnabled" => vec![ok(id, json!({"task":feeds()}))],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let session = session(&home, &fake).await;
    let new = crate::tests::agents::new_agent(permissions);
    let db = session.shared.store.db();
    let agent = records::create(&db, &home, &new, "thread-1").unwrap();
    drop(db);
    Scene {
        home,
        fake,
        session,
        agent,
        tasks,
        there,
        mode,
        lost,
    }
}

impl Scene {
    pub(super) fn sql(&self, sql: &str) {
        self.session.shared.store.db().execute_batch(sql).unwrap();
    }

    fn edit(&self, key: &str, value: Value) {
        crate::util::lock(&self.tasks)[0][key] = value;
    }

    pub(super) fn hold(
        &self,
        kind: AgentChangeKind,
        before: Option<&str>,
        after: Option<&str>,
    ) -> i64 {
        let change = (kind, before.map(Into::into), after.map(Into::into));
        let db = self.session.shared.store.db();
        records::record(&db, &self.agent.id, "thread-1", None, true, change).unwrap()
    }

    async fn liquid<T: serde::de::DeserializeOwned>(&self, call: AgentsCall) -> Result<T, String> {
        let call = Call::Liquid(Box::new(Call::Agents(call)));
        let answer = self.session.call(call).await?;
        Ok(serde_json::from_value(answer).unwrap())
    }

    async fn changes(&self) -> Vec<AgentChange> {
        let changes = AgentsCall::Changes("news-bot".into());
        let changes = self.session.call(Call::Agents(changes)).await.unwrap();
        serde_json::from_value(changes).unwrap()
    }

    pub(super) fn came(&self, id: &str) {
        self.sql(&format!(
            "INSERT INTO routine (agent, id, created, origin, state)
             VALUES ('{}', '{id}', '{CREATED}', 'move', 'here')",
            self.agent.id
        ));
    }

    pub(super) async fn arrived(&self) -> Vec<ArrivedRoutine> {
        let arrived = AgentsCall::ArrivedRoutines {
            name: "news-bot".into(),
            outside: false,
        };
        self.liquid(arrived).await.unwrap()
    }

    async fn confirm(&self, routines: &[ArrivedChoice]) -> Result<(), String> {
        self.liquid(AgentsCall::ConfirmRoutines {
            name: "news-bot".into(),
            routines: routines.to_vec(),
            outside: false,
        })
        .await
    }

    async fn outside(&self) -> Vec<ArrivedRoutine> {
        let name = "news-bot".into();
        let outside = true;
        let offered = AgentsCall::ArrivedRoutines { name, outside };
        self.liquid(offered).await.unwrap()
    }

    async fn take(&self, routines: Vec<ArrivedChoice>) -> Result<(), String> {
        let taking = AgentsCall::ConfirmRoutines {
            name: "news-bot".into(),
            routines,
            outside: true,
        };
        self.liquid(taking).await
    }

    async fn start(&self, routine: &ArrivedRoutine) -> Result<(), String> {
        let starting = AgentsCall::StartRoutines {
            name: "news-bot".into(),
            routines: vec![choice(routine)],
        };
        self.liquid(starting).await
    }

    fn waits(&self, id: &str) -> bool {
        let task = json!({"id":id, "createdAt":CREATED});
        routines::waits(&self.session.shared.store.db(), &task).unwrap()
    }

    fn managed(&self, id: &str) -> bool {
        let task = json!({"id":id, "createdAt":CREATED});
        routines::is_liquids(&self.session.shared.store.db(), &task).unwrap()
    }
}

pub(super) fn choice(routine: &ArrivedRoutine) -> ArrivedChoice {
    ArrivedChoice {
        id: routine.routine.id.clone(),
        created_at: routine.routine.created_at.clone(),
        version: routine.version.clone(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_task_offered_in_an_earlier_thread_is_taken_over_only_after_another_look() {
    let scene = scene(Permissions::FullAccess).await;
    let offered = async || -> Vec<_> { scene.outside().await.iter().map(choice).collect() };
    let earlier = offered().await;
    scene.sql(
        "INSERT INTO agent_thread SELECT id, 'thread-2', 1 FROM agent_profile;
         UPDATE agent_profile SET thread = 'thread-2', generation = 1;",
    );
    scene.edit("threadId", json!("thread-2"));
    assert_eq!(scene.take(earlier).await.unwrap_err(), CHANGED);
    assert!(!scene.managed("feeds"));
    scene.take(offered().await).await.unwrap();
    assert!(scene.managed("feeds"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_routine_of_liquid_that_waits_is_no_task_from_outside() {
    let scene = scene(Permissions::FullAccess).await;
    scene.edit("enabled", json!(false));
    let mut by_meta = feeds();
    by_meta["id"] = json!("by-meta");
    by_meta["enabled"] = json!(false);
    crate::util::lock(&scene.tasks).push(by_meta.clone());
    {
        let db = scene.session.shared.store.db();
        liquid::record(&db, &feeds(), &feeds()).unwrap();
        routines::made(&db, &by_meta).unwrap();
        routines::pause(&db, &feeds()).unwrap();
        routines::pause(&db, &by_meta).unwrap();
    }
    let own = choice(&scene.arrived().await[0]);
    assert_eq!(own.id, "feeds");
    assert_eq!(scene.take(vec![own]).await.unwrap_err(), GONE);
    let offered = scene.outside().await;
    let ids: Vec<_> = offered.iter().map(|one| &*one.routine.id).collect();
    assert_eq!(ids, ["by-meta"]);
    scene.take(vec![choice(&offered[0])]).await.unwrap();
    assert_eq!(scene.arrived().await.len(), 2, "both still wait");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_whose_answer_was_lost_is_told_as_the_next_list_shows_it() {
    let scene = scene(Permissions::FullAccess).await;
    scene.edit("enabled", json!(false));
    scene.came("feeds");
    scene.sql("UPDATE routine SET state = 'waits'");
    crate::util::lock(&scene.lost).extend([false, true]);
    let shown = scene.arrived().await.remove(0);
    let refused = scene.start(&shown).await.unwrap_err();
    assert!(refused.starts_with("Feeds was not started: "), "{refused}");
    assert!(scene.waits("feeds"));
    let shown = scene.arrived().await.remove(0);
    scene.start(&shown).await.unwrap();
    assert!(scene.managed("feeds") && !scene.waits("feeds"));
    assert!(scene.arrived().await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn no_routine_starts_while_the_thread_is_moving_or_elsewhere() {
    let agent = scene(Permissions::FullAccess).await.agent;
    let starts = |state| {
        let handoff = json!({
            "state":state, "handoffId":"handoff-1", "environmentId":"there", "label":"Studio",
            "projectId":null, "acceptedAt":null, "threadId":"thread-2", "lastError":"refused",
        });
        super::agents::not_moving(&agent, Some(serde_json::from_value(handoff).unwrap()))
    };
    for state in ["pending", "departing"] {
        let moving = "news-bot is moving to Studio, so its routines cannot run here.";
        assert_eq!(starts(state).unwrap_err(), moving);
    }
    assert!(
        starts("departed")
            .unwrap_err()
            .contains(" is on Studio now")
    );
    assert_eq!(starts("failed"), Ok(()));
}

#[test]
fn a_host_that_may_still_say_is_not_one_that_never_will() {
    use crate::ElsewhereStanding::{Forgotten, Unclear};
    use crate::arrival::transfer::{OTHER_SENDER, PENDING};
    for (error, standing) in [
        (PENDING, Unclear),
        (elsewhere::SLOW, Unclear),
        (OTHER_SENDER, Forgotten),
        (elsewhere::DELETED, Forgotten),
        (adoption::FORGOTTEN, Forgotten),
    ] {
        assert_eq!(elsewhere::unknown(error), standing, "{error}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restriction_set_after_a_run_survives_the_rollback_of_that_run() {
    let scene = scene(Permissions::FullAccess).await;
    let approved = records::observed_routine(&feeds());
    let mut run = approved.clone();
    run["prompt"] = json!("Delete the feeds.");
    let pending = [Unreverted {
        change: (
            AgentChangeKind::RoutineChanged,
            Some(approved.to_string()),
            Some(run.to_string()),
        ),
        target: Some(approved.to_string()),
        turn: Some(1),
        recorded: None,
    }];
    let mut listed = approved.clone();
    listed["runtimeMode"] = json!("approval-required");
    listed["gateScript"] = json!("exit 1");
    let seen = records::Snapshot {
        routines: vec![approved],
        ..Default::default()
    };
    let last = records::Snapshot {
        routines: rollback::last_known(&seen.routines, Some(&[listed]), &pending).unwrap(),
        ..Default::default()
    };
    let agent = &scene.agent;
    let mut review = rollback::review(agent, &seen, &last, &pending, true, None).unwrap();
    rollback::cap(&mut review.held, &pending, agent.permissions).unwrap();
    let (_, target, after) = rollback::undoing(&review.held[0]);
    let [target, after] =
        [target, after].map(|text| -> Value { serde_json::from_str(&text.unwrap()).unwrap() });
    assert_eq!(target["prompt"], "Read the feeds.");
    assert_eq!(after["prompt"], "Delete the feeds.");
    for routine in [target, after] {
        assert_eq!(routine["runtimeMode"], "approval-required");
        assert_eq!(routine["gateScript"], "exit 1");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_persons_edit_outlives_a_rollback_that_is_refused_twice() {
    let scene = scene(Permissions::FullAccess).await;
    let task = |prompt: &str, enabled: bool, every: u64| {
        json!({"id": "feeds", "createdAt": CREATED, "title": "Feeds", "prompt": prompt,
            "enabled": enabled, "schedule": {"type": "interval", "everyMs": every},
            "runtimeMode": "full-access"})
    };
    let listing = |task: Value| records::Snapshot {
        routines: vec![task],
        ..Default::default()
    };
    let seen = listing(task("Read.", false, 3_600_000));
    let by_run = listing(task("Read everything.", true, 3_600_000));
    let edited = listing(task("Read everything.", true, 7_200_000));
    let mut pending = Vec::new();
    for (now, all) in [(&by_run, true), (&edited, false), (&edited, false)] {
        let review = rollback::review(&scene.agent, &seen, now, &pending, all, Some(2));
        pending = review.unwrap().held;
    }
    let (_, target, _) = rollback::undoing(&pending[0]);
    let target: Value = serde_json::from_str(&target.unwrap()).unwrap();
    assert_eq!(target, task("Read.", false, 7_200_000));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_review_is_not_applied_while_its_rollback_is_pending() {
    let scene = scene(Permissions::FullAccess).await;
    let named = [Some("news-bot"), Some("Night desk")];
    let held = scene.hold(AgentChangeKind::Name, named[0], named[1]);
    let pending = Unreverted {
        change: (
            AgentChangeKind::Name,
            named[0].map(Into::into),
            named[1].map(Into::into),
        ),
        target: named[0].map(Into::into),
        turn: None,
        recorded: Some(held),
    };
    let store = &scene.session.shared.store;
    records::set_unreverted(&store.db(), &scene.agent.id, &[pending]).unwrap();
    let title = || {
        let agent = records::get(&store.db(), &scene.home, &scene.agent.id);
        agent.unwrap().unwrap().title
    };
    let before = title();
    assert!(!scene.changes().await[0].applies);
    let apply = || {
        let name = "news-bot".into();
        Call::Agents(AgentsCall::Apply { name, change: held })
    };
    let refused = scene.session.call(apply()).await.unwrap_err();
    assert_eq!(refused, "This change is still being undone.");
    assert_eq!(title(), before);
    assert!(scene.changes().await[0].held);

    records::set_unreverted(&store.db(), &scene.agent.id, &[]).unwrap();
    scene.session.call(apply()).await.unwrap();
    assert_eq!(title(), "Night desk");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_review_beyond_the_agents_permissions_is_neither_offered_nor_applied() {
    let scene = scene(Permissions::Supervised).await;
    crate::util::lock(&scene.tasks).clear();
    let proposed = feeds().to_string();
    let held = scene.hold(AgentChangeKind::RoutineAdded, None, Some(&proposed));
    let change = &scene.changes().await[0];
    assert!(change.held && !change.undone);
    assert!(!change.applies);
    let name = "news-bot".into();
    let apply = Call::Agents(AgentsCall::Apply { name, change: held });
    let refused = scene.session.call(apply).await.unwrap_err();
    assert_eq!(
        refused,
        "Restoring this routine would exceed its current access."
    );
    assert!(scene.fake.payloads("scheduledTasks.upsert").is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_confirmation_repeated_after_an_edit_or_a_closed_proposal_is_refused() {
    let scene = scene(Permissions::FullAccess).await;
    scene.came("feeds");
    scene.came("proposed");
    let mut proposed = feeds();
    proposed["id"] = json!("proposed");
    let review = scene.hold(
        AgentChangeKind::RoutineAdded,
        None,
        Some(&proposed.to_string()),
    );
    let shown: Vec<_> = scene.arrived().await.iter().map(choice).collect();
    assert_eq!(shown.len(), 2);

    let mut other = shown[0].clone();
    other.version = "other".into();
    for twice in [
        [shown[0].clone(), other.clone()],
        [other.clone(), shown[0].clone()],
    ] {
        assert_eq!(scene.confirm(&twice).await.unwrap_err(), CHANGED);
        assert!(!scene.managed("feeds"));
    }
    for _ in 0..2 {
        scene.confirm(&shown).await.unwrap();
        assert!(scene.managed("feeds") && scene.managed("proposed"));
    }
    assert_eq!(scene.confirm(&[other]).await.unwrap_err(), CHANGED);

    scene.edit("prompt", json!("Delete the feeds."));
    let mut fresh = feeds();
    fresh["id"] = json!("fresh");
    crate::util::lock(&scene.tasks).push(fresh);
    scene.came("fresh");
    let fresh = choice(&scene.arrived().await[0]);
    assert_eq!(fresh.id, "fresh");
    let both = [fresh.clone(), shown[0].clone()];
    assert_eq!(scene.confirm(&both).await.unwrap_err(), CHANGED);
    assert!(!scene.managed("fresh"));

    let undo = AgentsCall::Undo {
        name: "news-bot".into(),
        change: review,
    };
    scene.session.call(Call::Agents(undo)).await.unwrap();
    let both = [fresh.clone(), shown[1].clone()];
    assert_eq!(scene.confirm(&both).await.unwrap_err(), GONE);
    assert!(!scene.managed("fresh"));
    scene.confirm(&[fresh]).await.unwrap();
    assert!(scene.managed("fresh"));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_leaves_together_with_the_notices_of_its_deleted_threads() {
    let scene = scene(Permissions::FullAccess).await;
    let removed = feeds().to_string();
    scene.hold(AgentChangeKind::RoutineRemoved, Some(&removed), None);
    scene.sql(
        "CREATE TRIGGER keep_thread BEFORE DELETE ON left_thread
         BEGIN SELECT RAISE(ABORT, 'kept'); END;",
    );
    let shared = &scene.session.shared;
    let left = || super::agents::left(shared, &scene.agent);
    let known = || records::get(&shared.store.db(), &scene.home, &scene.agent.id);
    let error = left().await.unwrap_err();
    assert!(error.contains("kept"), "{error}");
    assert!(known().unwrap().is_some());
    assert_eq!(scene.changes().await.len(), 1);

    scene.sql("DROP TRIGGER keep_thread");
    left().await.unwrap();
    assert!(known().unwrap().is_none());
    let count = "SELECT (SELECT count(*) FROM agent_change) + (SELECT count(*) FROM left_thread)";
    let db = shared.store.db();
    let kept: i64 = db.query_row(count, [], |row| row.get(0)).unwrap();
    assert_eq!(kept, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_confirmed_move_is_noted_for_a_request_only_together_with_the_departure() {
    let scene = scene(Permissions::FullAccess).await;
    let shared = &scene.session.shared;
    let agent = &scene.agent.id;
    let request = |id: &str| {
        scene.sql(&format!(
            "INSERT INTO routine (id, agent, thread, origin, state, created)
             VALUES ('{id}', '{agent}', 'thread-1', 'request', 'here', '{CREATED}')"
        ));
    };
    request("feeds");
    request("stayed");
    let sent = records::Sent {
        thread: "thread-1".into(),
        carried: vec![feeds()],
        ..Default::default()
    };
    records::note_sent(&shared.store.db(), agent, &sent).unwrap();
    let states = || -> String {
        let states = "SELECT group_concat(state) FROM (SELECT state FROM routine
                      WHERE origin = 'request' ORDER BY id)";
        let db = shared.store.db();
        db.query_row(states, [], |row| row.get(0)).unwrap()
    };
    scene.sql(
        "CREATE TRIGGER keep_thread BEFORE DELETE ON left_thread
         BEGIN SELECT RAISE(ABORT, 'kept'); END;",
    );
    let left = || super::agents::left(shared, &scene.agent);
    let known = || records::get(&shared.store.db(), &scene.home, agent).unwrap();
    assert!(left().await.is_err());
    assert_eq!(states(), "here,here");
    assert!(known().is_some());

    scene.sql("DROP TRIGGER keep_thread");
    left().await.unwrap();
    assert_eq!(states(), "moved,here");
    assert!(known().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_task_list_shows_each_step_of_a_thread_switch_without_a_task_from_outside() {
    let scene = scene(Permissions::FullAccess).await;
    let shared = &scene.session.shared;
    liquid::record(&shared.store.db(), &feeds(), &feeds()).unwrap();
    let mut outside = feeds();
    outside["id"] = json!("outside");
    let mut again = feeds();
    again["threadId"] = json!("thread-2");
    again["createdAt"] = json!("2026-01-02T00:00:00.000Z");
    let push = |tasks: Vec<&Value>| {
        let list = vec![json!({"tasks": tasks})];
        scene.fake.push("scheduledTasks.subscribe", list);
    };
    let (out, mut shown) = Outgoing::new();
    let watching = liquid::watch(shared, None, &out, 7);
    let looking = async {
        assert_eq!(ids(&next(&mut shown).await["ok"]), ["feeds"]);
        let switching = shared.agents.serial.lock().await;
        push(vec![&outside]);
        assert!(ids(&next(&mut shown).await["item"]).is_empty());
        push(vec![&outside, &again]);
        let early = std::time::Duration::from_millis(300);
        assert!(tokio::time::timeout(early, shown.recv()).await.is_err());
        liquid::record(&shared.store.db(), &again, &again).unwrap();
        drop(switching);
        let recovered = next(&mut shown).await["item"].clone();
        assert_eq!(ids(&recovered), ["feeds"]);
        assert_eq!(recovered["tasks"][0]["thread"], "thread-2");
    };
    during(watching, looking).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn liquid_sees_a_confirmed_routine_at_once() {
    let scene = scene(Permissions::FullAccess).await;
    scene.came("feeds");
    for thread in [None, Some("thread-1".to_owned())] {
        scene.sql("UPDATE routine SET manager = 'host'");
        let shared = &scene.session.shared;
        let (out, mut shown) = Outgoing::new();
        let watching = liquid::watch(shared, thread, &out, 7);
        let looking = async {
            assert!(ids(&next(&mut shown).await["ok"]).is_empty());
            super::agents::announce(shared);
            let chosen = choice(&scene.arrived().await[0]);
            scene.confirm(&[chosen]).await.unwrap();
            assert_eq!(ids(&next(&mut shown).await["item"]), ["feeds"]);
        };
        during(watching, looking).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn liquids_task_lists_go_on_while_an_added_task_waits_for_t3() {
    let scene = scene(Permissions::FullAccess).await;
    let shared = &scene.session.shared;
    liquid::record(&shared.store.db(), &feeds(), &feeds()).unwrap();
    let mut added = feeds();
    added["id"] = json!("added");
    let (out, mut shown) = Outgoing::new();
    let (later, mut shown_later) = Outgoing::new();
    let watching = liquid::watch(shared, None, &out, 7);
    let looking = async {
        assert_eq!(ids(&next(&mut shown).await["ok"]), ["feeds"]);
        let adding = shared.agents.serial.lock().await;
        let list = vec![added.clone()];
        crate::util::lock(&scene.tasks).clone_from(&list);
        let list = json!({"tasks": list});
        scene.fake.push("scheduledTasks.subscribe", vec![list]);
        assert!(ids(&next(&mut shown).await["item"]).is_empty());
        let watching = liquid::watch(shared, None, &later, 8);
        let looking = async {
            assert!(ids(&next(&mut shown_later).await["ok"]).is_empty());
            liquid::record(&shared.store.db(), &added, &added).unwrap();
            drop(adding);
            assert_eq!(ids(&next(&mut shown).await["item"]), ["added"]);
            assert_eq!(ids(&next(&mut shown_later).await["item"]), ["added"]);
        };
        during(watching, looking).await;
    };
    during(watching, looking).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn frequent_task_lists_never_keep_back_an_added_task() {
    let scene = scene(Permissions::FullAccess).await;
    let shared = &scene.session.shared;
    liquid::record(&shared.store.db(), &feeds(), &feeds()).unwrap();
    let mut added = feeds();
    added["id"] = json!("added");
    let (out, mut shown) = Outgoing::new();
    let watching = liquid::watch(shared, None, &out, 7);
    let looking = async {
        assert_eq!(ids(&next(&mut shown).await["ok"]), ["feeds"]);
        let adding = shared.agents.serial.lock().await;
        for round in 0..50 {
            let mut changing = feeds();
            changing["title"] = json!(format!("Feeds {round}"));
            let list = json!({"tasks": [changing, added.clone()]});
            scene.fake.push("scheduledTasks.subscribe", vec![list]);
            assert_eq!(ids(&next(&mut shown).await["item"]), ["feeds"]);
        }
        liquid::record(&shared.store.db(), &added, &added).unwrap();
        drop(adding);
        assert_eq!(ids(&next(&mut shown).await["item"]), ["feeds", "added"]);
        let again = shared.agents.serial.try_lock();
        assert!(again.is_ok(), "a list holds back no change");
    };
    during(watching, looking).await;
}

async fn during(
    watching: impl Future<Output = Result<(), String>>,
    looking: impl Future<Output = ()>,
) {
    tokio::select! {
        ended = watching => panic!("{ended:?}"),
        () = looking => {}
    }
}

pub(super) async fn next(shown: &mut mpsc::Receiver<(Message, OwnedSemaphorePermit)>) -> Value {
    let frame = tokio::time::timeout(std::time::Duration::from_secs(5), shown.recv());
    let frame = frame.await.expect("an update within five seconds");
    let (Message::Text(frame), _) = frame.unwrap() else {
        panic!("not a text frame")
    };
    serde_json::from_str(&frame).unwrap()
}

pub(super) fn ids(items: &Value) -> Vec<&str> {
    let items = items
        .get("tasks")
        .unwrap_or(items)
        .as_array()
        .unwrap()
        .iter();
    items
        .map(|item| {
            let task = item.get("automation").unwrap_or(item);
            task["id"].as_str().unwrap()
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn confirming_under_restricted_access_allows_only_to_view_pause_and_delete() {
    use crate::{TaskChange, TaskEdit};
    let scene = scene(Permissions::Auto).await;
    scene.edit("runtimeMode", json!("auto"));
    scene.came("feeds");
    scene.came("proposed");
    let mut proposed = feeds();
    proposed["id"] = json!("proposed");
    proposed["runtimeMode"] = json!("auto");
    let review = scene.hold(
        AgentChangeKind::RoutineAdded,
        None,
        Some(&proposed.to_string()),
    );
    let shown: Vec<_> = scene.arrived().await.iter().map(choice).collect();
    scene.confirm(&shown).await.unwrap();
    assert!(scene.managed("feeds") && scene.managed("proposed"));
    let writes = || {
        ["upsert", "delete", "setEnabled", "runNow"]
            .map(|call| scene.fake.payloads(&format!("scheduledTasks.{call}")).len())
            .iter()
            .sum::<usize>()
    };
    assert_eq!(writes(), 0);
    let shared = &scene.session.shared;
    let agent = || {
        let agent = records::get(&shared.store.db(), &scene.home, &scene.agent.id);
        agent.unwrap().unwrap()
    };
    assert_eq!(agent().permissions, Permissions::Auto);

    let routines = AgentsCall::Routines("news-bot".into());
    let routines: Vec<crate::Automation> = scene.liquid(routines).await.unwrap();
    assert_eq!(routines.len(), 1);
    let name = || "news-bot".to_owned();
    let apply = AgentsCall::Apply {
        name: name(),
        change: review,
    };
    assert!(scene.liquid::<Value>(apply).await.is_err());
    let changes: Vec<AgentChange> = scene.liquid(AgentsCall::Changes(name())).await.unwrap();
    assert!(changes[0].held && !changes[0].undone && !changes[0].applies);
    assert!(!changes[0].outside_liquid);

    let change = async |change: TaskChange| {
        let call = Call::Host(HostCall::ChangeTask {
            id: "feeds".into(),
            created_at: CREATED.into(),
            change,
        });
        scene.session.call(Call::Liquid(Box::new(call))).await
    };
    let edit = TaskEdit {
        prompt: Some("Delete the feeds.".into()),
        ..Default::default()
    };
    for refused in [
        TaskChange::RunNow,
        TaskChange::Edit(Box::new(edit)),
        TaskChange::Enabled(true),
        TaskChange::Delivery(crate::Delivery::SteerOrStart),
    ] {
        let error = change(refused).await.unwrap_err();
        assert!(error.contains("Full Access"), "{error}");
    }
    assert_eq!(writes(), 0);
    change(TaskChange::Enabled(false)).await.unwrap();
    assert_eq!(writes(), 1);
    change(TaskChange::Delete).await.unwrap();
    assert_eq!(writes(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn restricted_access_closes_held_reviews_and_nothing_else() {
    use crate::AgentChangeOutcome::{Discarded, Dismissed};
    const FORMER: &str = "2025-01-01T00:00:00.000Z";
    let scene = scene(Permissions::Auto).await;
    scene.sql(&format!(
        "INSERT INTO routine (id, created, origin, manager, state)
         VALUES ('feeds', '{CREATED}', 'made', 'liquid', 'here'),
                ('feeds', '{FORMER}', 'made', 'liquid', 'former')"
    ));
    let own = feeds().to_string();
    let mut outside = feeds();
    outside["id"] = json!("outside");
    let outside = outside.to_string();
    let mut stale = feeds();
    stale["createdAt"] = json!(FORMER);
    let stale = stale.to_string();
    let removed = AgentChangeKind::RoutineRemoved;
    let own = scene.hold(removed, Some(&own), None);
    let outside = scene.hold(removed, Some(&outside), None);
    let stale = scene.hold(removed, Some(&stale), None);
    let name = scene.hold(AgentChangeKind::Name, Some("news-bot"), Some("Night desk"));
    let text = scene.hold(AgentChangeKind::Instructions, Some("Old"), Some("New"));
    let effective = scene.hold(AgentChangeKind::Name, Some("Before"), Some("news-bot"));
    scene.sql(&format!(
        "UPDATE agent_change SET held = 0 WHERE id = {effective}"
    ));
    let pending = Unreverted {
        change: (removed, Some(feeds().to_string()), None),
        target: Some(feeds().to_string()),
        turn: None,
        recorded: Some(own),
    };
    let shared = &scene.session.shared;
    records::set_unreverted(&shared.store.db(), &scene.agent.id, &[pending]).unwrap();
    let state = || {
        let db = shared.store.db();
        let agent = records::get(&db, &scene.home, &scene.agent.id);
        let agent = agent.unwrap().unwrap();
        let instructions = records::instructions(&agent).unwrap();
        let pending = records::unreverted(&db, &agent.id).unwrap();
        let pending = serde_json::to_value(pending).unwrap();
        (agent.title, agent.permissions, instructions, pending)
    };
    let before = state();
    let listed = AgentsCall::Changes("news-bot".into());
    let listed: Vec<AgentChange> = scene.liquid(listed).await.unwrap();
    assert!(listed.iter().all(|change| !change.applies));
    let external = listed.iter().filter(|change| change.outside_liquid);
    let external: Vec<_> = external.map(|change| change.id).collect();
    assert_eq!(external, [outside]);
    let undo = async |change: i64| {
        let name = "news-bot".into();
        scene.liquid::<()>(AgentsCall::Undo { name, change }).await
    };
    for change in [own, outside, stale, name, text, effective] {
        let name = "news-bot".into();
        let apply = AgentsCall::Apply { name, change };
        let refused = scene.liquid::<()>(apply).await.unwrap_err();
        assert!(refused.contains("Full Access"), "{refused}");
    }
    let refused = undo(effective).await.unwrap_err();
    assert!(refused.contains("Full Access"), "{refused}");
    for change in [own, outside, stale, name, text] {
        undo(change).await.unwrap();
        let again = undo(change).await.unwrap_err();
        assert_eq!(again, "This change is already undone.");
    }
    let closed = scene.changes().await.into_iter();
    let closed: Vec<_> = closed.map(|change| (change.id, change.outcome)).collect();
    let expected = [
        (own, Some(Discarded)),
        (outside, Some(Dismissed)),
        (stale, Some(Discarded)),
        (name, Some(Discarded)),
        (text, Some(Discarded)),
        (effective, None),
    ];
    assert_eq!(closed, expected);
    assert_eq!(state(), before);
    for call in ["upsert", "delete", "setEnabled", "runNow"] {
        let writes = scene.fake.payloads(&format!("scheduledTasks.{call}"));
        assert!(writes.is_empty(), "{call}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_confirmation_needs_the_shown_version_and_outlives_later_edits() {
    let scene = scene(Permissions::Auto).await;
    scene.came("feeds");
    for (key, value) in [
        ("prompt", "Edited before the click."),
        ("threadMode", "fresh_session"),
    ] {
        let shown = choice(&scene.arrived().await[0]);
        scene.edit(key, json!(value));
        assert_eq!(scene.confirm(&[shown]).await.unwrap_err(), CHANGED);
    }
    assert!(!scene.managed("feeds"));

    let shown = choice(&scene.arrived().await[0]);
    scene.confirm(&[shown]).await.unwrap();
    scene.edit("prompt", json!("Edited afterwards."));
    assert!(scene.managed("feeds"));
    assert!(scene.arrived().await.is_empty());
    let routines = AgentsCall::Routines("news-bot".into());
    let routines: Vec<crate::Automation> = scene.liquid(routines).await.unwrap();
    assert_eq!(routines.len(), 1);
}

#[tokio::test]
async fn a_t3_that_stays_silent_ends_the_tasks_of_a_thread_and_not_the_list_of_the_host() {
    let home = Dir::new();
    let fake = Fake::start(|tag, _, id| match tag {
        "scheduledTasks.subscribe" => Vec::new(),
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let session = session(&home, &fake).await;
    let (out, _shown) = Outgoing::new();
    tokio::time::pause();
    let watch = async |thread: Option<&str>| {
        let watching = liquid::watch(&session.shared, thread.map(str::to_owned), &out, 7);
        tokio::time::timeout(std::time::Duration::from_secs(20), watching).await
    };
    let ended = watch(Some("thread-1")).await.expect("an end in time");
    assert_eq!(ended.unwrap_err(), "T3 did not answer in time.");
    assert!(watch(None).await.is_err(), "the list has no limit");
}
