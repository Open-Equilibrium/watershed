use super::deleted::*;
use super::handoff::{
    depart, departing_bot, hold, left, move_lost_once, moved_once, point_at, store,
};
use super::*;
use meta_harness_core::harness::mutation::{self, Loss};
use meta_harness_core::{RoutineStanding, ScheduledTasks, Watch};

struct Asker {
    service: Service,
    host: remote::Host,
    liquid: remote::Host,
    project: remote::Project,
    agent: Agent,
    repo: PathBuf,
    home: PathBuf,
    _dir: tempdir::Dir,
}

pub(super) fn requested(id: &str) -> NewRoutine {
    NewRoutine {
        id: Some(id.into()),
        ..every_hour("Asked", "Read the news.")
    }
}

pub(super) async fn asked(
    host: &remote::Host,
    thread: &str,
    routine: NewRoutine,
) -> Result<RoutineStanding, String> {
    let _ = host
        .agent_routine_prepare(routine.id.as_deref().unwrap())
        .await;
    host.agent_routine_request(thread, routine).await
}

async fn stands(host: &remote::Host, id: &str, expected: RoutineStanding) {
    let told = host.agent_routine_standing(id).await;
    assert_eq!(told, Ok(expected), "{id}");
}

async fn told(host: &remote::Host, id: &str, expected: RoutineStanding) {
    stands(host, id, expected).await;
    let answers = [
        host.agent_routine_withdraw(id).await,
        host.agent_routine_leave(id).await,
    ];
    assert_eq!(answers, [Ok(expected), Ok(expected)], "{id}");
}

fn once_at(id: &str, at: String) -> NewRoutine {
    NewRoutine {
        prompt: format!("Run {id} once."),
        schedule: Schedule {
            kind: ScheduleKind::Once,
            every_ms: None,
            run_at: Some(at),
            ..requested(id).schedule
        },
        ..requested(id)
    }
}

impl Asker {
    async fn new() -> Self {
        let (_dir, repo, home) = fixture();
        let (service, host) = start_service(&home).await;
        let agent = host.agent_create(news_bot(&repo)).await.unwrap();
        let project = host.project(&repo).await.unwrap();
        opened(&project, &agent.thread).await;
        Self {
            liquid: host.clone().for_liquid(),
            service,
            host,
            project,
            agent,
            repo,
            home,
            _dir,
        }
    }

    async fn ask(&self, routine: NewRoutine) -> Result<RoutineStanding, String> {
        asked(&self.liquid, &self.agent.thread, routine).await
    }

    async fn restarted(self) -> Self {
        let Self {
            service,
            host,
            liquid,
            project,
            ..
        } = self;
        drop((host, liquid, project));
        service.stop().await;
        let (service, host) = start_service(&self.home).await;
        Self {
            project: host.project(&self.repo).await.unwrap(),
            liquid: host.clone().for_liquid(),
            service,
            host,
            agent: self.agent,
            repo: self.repo,
            home: self.home,
            _dir: self._dir,
        }
    }

    async fn runs(&self, prompt: &str) -> usize {
        let thread = self.project.open(&self.agent.thread).await.unwrap();
        let turns = thread.snapshot().await.unwrap().turns;
        let prompts = turns.iter().map(|turn| turn.prompt.matches(prompt).count());
        prompts.sum()
    }

    async fn delete_task(&self, id: &str) {
        t3_call(&self.home, "scheduledTasks.delete", json!({"id": id})).await;
    }
}

struct Leaving {
    link: Hosts,
    thread: remote::Thread,
    liquid: remote::Host,
    home: PathBuf,
    there: PathBuf,
    dir: tempdir::Dir,
}

impl Leaving {
    async fn new() -> Self {
        let dir = tempdir::Dir::new();
        let (link, thread) = departing_bot(dir.path()).await;
        Self {
            liquid: link.a.1.clone().for_liquid(),
            link,
            thread,
            home: dir.path().join("a"),
            there: dir.path().join("b"),
            dir,
        }
    }

    async fn ask(&self, routine: NewRoutine) -> Result<RoutineStanding, String> {
        asked(&self.liquid, self.thread.id(), routine).await
    }

    async fn delete_thread(&self) {
        let root = self.dir.path().join("repo-a");
        let project = self.link.a.1.project(&root).await.unwrap();
        delete(&project, self.thread.id()).await;
    }

    async fn restarted(self) -> (tempdir::Dir, Service, remote::Host) {
        let (service, host) = self.link.a;
        drop((host, self.liquid, self.thread));
        service.stop().await;
        let (service, host) = start_service(&self.home).await;
        (self.dir, service, host.for_liquid())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_routine_is_requested_by_liquid_for_a_current_thread_and_created_once() {
    let asker = Asker::new().await;
    let (liquid, thread) = (&asker.liquid, &asker.agent.thread);
    let webhook = |id: &str| {
        let mut routine = requested(id);
        routine.schedule.kind = ScheduleKind::Webhook;
        routine.schedule.every_ms = None;
        routine
    };
    let unprepared = liquid.agent_routine_request(thread, requested("asked"));
    assert_refused(unprepared.await, "no record");
    let direct = asked(&asker.host, thread, requested("asked")).await;
    assert!(direct.is_err());
    let elsewhere = asked(liquid, "another-thread", requested("asked")).await;
    assert!(elsewhere.is_err());
    assert_refused(asker.ask(webhook("asked")).await, "set times");
    stands(liquid, "asked", RoutineStanding::Absent).await;
    assert!(t3_tasks(&asker.home).await.is_empty(), "T3 was not asked");
    let made = asker.ask(requested("asked")).await;
    assert_eq!(made, Ok(RoutineStanding::Unchanged));
    assert!(asker.ask(requested("asked")).await.is_err(), "it is there");
    let offset = once_at("offset", "2999-01-01T07:30:00+01:00".into());
    asker.ask(offset).await.unwrap();
    stands(liquid, "offset", RoutineStanding::Unchanged).await;
    let ordinary = liquid.agent_routine_add("news-bot", webhook("ordinary"));
    ordinary.await.unwrap();
    let second = remote::Host::connect(&asker.home, "second").await.unwrap();
    let second = second.for_liquid();
    for id in ["one", "two", "three"] {
        let (one, other) = tokio::join!(
            asker.ask(requested(id)),
            asked(&second, thread, requested(id))
        );
        assert!(one.is_ok() != other.is_ok(), "{one:?} {other:?}");
    }
    let there = t3_tasks(&asker.home).await;
    assert_eq!(there.len(), 6);
    let db = store(&asker.home, ".");
    db.execute_batch("ALTER TABLE routine RENAME TO kept")
        .unwrap();
    assert!(liquid.agent_routine_withdraw("asked").await.is_err());
    assert_eq!(t3_tasks(&asker.home).await, there);
    let mut rows = db.prepare("SELECT * FROM kept").unwrap();
    let columns = rows.column_count();
    let mut rows = rows.query([]).unwrap();
    while let Some(row) = rows.next().unwrap() {
        for at in 0..columns {
            if let rusqlite::types::ValueRef::Text(text) = row.get_ref(at).unwrap() {
                let text = String::from_utf8_lossy(text);
                assert!(!text.contains("news.") && !text.contains("Asked"), "{text}");
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_requested_routine_is_never_told_as_removed_while_its_agent_gets_another_thread() {
    let asker = Asker::new().await;
    asker.ask(requested("asked")).await.unwrap();
    delete(&asker.project, &asker.agent.thread).await;
    let told = settle("the routine is there again", async || {
        let told = asker.liquid.agent_routine_withdraw("asked").await.unwrap();
        let gone = matches!(told, RoutineStanding::Removed | RoutineStanding::Withdrawn);
        assert!(!gone, "{told:?}");
        (told != RoutineStanding::Unknown).then_some(told)
    })
    .await;
    assert_eq!(told, RoutineStanding::Unchanged);
    assert_eq!(routines(&asker.host).await, ["Asked"]);
    settle(
        "the switch has ended and its first turn was looked at",
        async || {
            let ended = "agent_profile WHERE previous IS NULL AND noticed ->> 0 = thread
                     AND noticed ->> 1 IS NOT NULL";
            (handoff::count(&store(&asker.home, "."), ended) == 1).then_some(())
        },
    )
    .await;
    let held = store(&asker.home, ".");
    held.execute_batch(
        "BEGIN; DELETE FROM agent_thread WHERE thread NOT IN (SELECT thread FROM agent_profile);
         UPDATE agent_profile SET previous = 'an-earlier-thread';
         CREATE TRIGGER still_switching BEFORE UPDATE OF previous ON agent_profile
         BEGIN SELECT RAISE(IGNORE); END; COMMIT",
    )
    .unwrap();
    asker.delete_task("asked").await;
    stands(&asker.liquid, "asked", RoutineStanding::Unknown).await;
    held.execute_batch("DROP TRIGGER still_switching; UPDATE agent_profile SET previous = NULL")
        .unwrap();
    settle("the routine is told as removed", async || {
        let told = asker.liquid.agent_routine_standing("asked").await.unwrap();
        (told == RoutineStanding::Removed).then_some(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_requested_routine_is_announced_once_it_is_liquids_even_if_the_next_read_fails() {
    let asker = Asker::new().await;
    let store = store(&asker.home, ".");
    store
        .execute_batch(
            "CREATE TRIGGER unreadable AFTER UPDATE ON routine WHEN NEW.state = 'here'
             BEGIN UPDATE agent_profile SET seen_routines = 'unreadable'; END;",
        )
        .unwrap();
    let mut announced = asker.host.agent_announcements().await.unwrap();
    let quiet = Duration::from_secs(2);
    while let Ok(told) = tokio::time::timeout(quiet, announced.recv()).await {
        assert_eq!(told, Ok(Some(())));
    }
    let told = asker.ask(requested("asked")).await;
    assert!(told.is_err(), "the read after the creation fails: {told:?}");
    let owned = "routine WHERE id = 'asked' AND manager = 'liquid'";
    assert_eq!(handoff::count(&store, owned), 1);
    super::announced(&mut announced).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn liquids_task_list_answers_while_t3_owes_an_add_its_answer() {
    let asker = Asker::new().await;
    let (liquid, home) = (&asker.liquid, &asker.home);
    asker.ask(requested("before")).await.unwrap();
    let ids = |tasks: Vec<ScheduledTask>| -> Vec<String> {
        tasks.into_iter().map(|task| task.automation.id).collect()
    };
    let mut open = liquid.watch_scheduled_tasks().await.unwrap();
    assert_eq!(ids(open.current().tasks), ["before"]);
    let (release, held) = tokio::sync::oneshot::channel();
    mutation::lose("owed", Loss::AnswerHeld(held));
    let bound = Duration::from_secs(10);
    let landed = async |list: &mut Watch<ScheduledTasks>| {
        let landing = async {
            while ids(list.current().tasks) != ["owed"] {
                list.changed().await.expect("the list stays open");
            }
        };
        let landing = tokio::time::timeout(bound, landing).await;
        landing.expect("a list shows the routine once it is Liquid's");
    };
    let watching = async {
        let made = settle("the routine in T3", async || {
            let tasks = t3_tasks(home).await;
            tasks.into_iter().find(|task| task["id"] == "owed")
        })
        .await;
        asker.delete_task("before").await;
        let seen = tokio::time::timeout(bound, async {
            while !open.current().tasks.is_empty() {
                let shown = ids(open.changed().await.expect("the list stays open").tasks);
                assert!(!shown.contains(&"owed".into()), "it is not Liquid's yet");
            }
        })
        .await;
        let late = tokio::time::timeout(bound, liquid.watch_scheduled_tasks()).await;
        release.send(()).unwrap();
        seen.expect("an open list waited for the owed answer");
        let late = late.expect("a new list waited for the owed answer");
        (made, late.unwrap())
    };
    let (added, (made, mut late)) = tokio::join!(asker.ask(requested("owed")), watching);
    assert_eq!(added, Ok(RoutineStanding::Unchanged));
    landed(&mut open).await;
    landed(&mut late).await;
    let tasks = t3_tasks(home).await;
    assert_eq!(tasks.len(), 1, "it is made once");
    assert_eq!(tasks[0]["createdAt"], made["createdAt"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_requested_routine_counts_as_unchanged_only_with_all_its_settings_and_its_origin() {
    let asker = Asker::new().await;
    let home = &asker.home;
    asker.ask(requested("asked")).await.unwrap();
    let original = t3_tasks(home).await.remove(0);
    let told = async || asker.liquid.agent_routine_withdraw("asked").await.unwrap();
    assert_eq!(told().await, RoutineStanding::Unchanged);
    for (key, value) in [
        ("enabled", json!(false)),
        ("title", json!("Other")),
        ("prompt", json!("Other")),
        (
            "schedule",
            json!({"type": "interval", "everyMs": 7_200_000}),
        ),
        ("sendMode", json!("auto")),
        ("runtimeMode", json!("approval-required")),
        ("threadMode", json!("new_thread")),
        ("threadMode", json!("fresh_session")),
        ("gateScript", json!("true")),
    ] {
        let mut edited = original.clone();
        edited[key] = value;
        t3_call(home, "scheduledTasks.upsert", edited).await;
        let edited = t3_tasks(home).await;
        assert_ne!(edited[0][key], original[key], "{key}");
        assert_eq!(told().await, RoutineStanding::Changed, "{key}");
        assert_eq!(t3_tasks(home).await, edited, "{key}");
        let mut before = original.clone();
        before["gateScript"] = json!(null);
        t3_call(home, "scheduledTasks.upsert", before).await;
        assert_eq!(told().await, RoutineStanding::Unchanged, "{key}");
    }
    asker.delete_task("asked").await;
    t3_call(home, "scheduledTasks.upsert", original).await;
    assert_eq!(told().await, RoutineStanding::Unproven, "a replacement");
    assert_eq!(t3_tasks(home).await.len(), 1);
    asker.delete_task("asked").await;
    let again = asker
        .liquid
        .agent_routine_add("news-bot", requested("asked"));
    again.await.unwrap();
    assert_eq!(told().await, RoutineStanding::Unproven, "one Liquid made");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unanswered_creation_is_settled_only_after_the_very_t3_that_got_it_ended() {
    let asker = Asker::new().await;
    mutation::lose("asked", Loss::Call);
    assert!(asker.ask(requested("asked")).await.is_err());
    let sql = "SELECT state, instance FROM routine WHERE id = 'asked'";
    let (state, received): (String, String) = store(&asker.home, ".")
        .query_row(sql, [], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap();
    assert_eq!(state, "sent");
    let served: serde_json::Value = serde_json::from_str(&received).unwrap();
    let runtime = json_file(&asker.home.join("t3/userdata/server-runtime.json"));
    assert_eq!(served["pid"], runtime["pid"], "the T3 that serves");
    told(&asker.liquid, "asked", RoutineStanding::Unknown).await;

    let asker = asker.restarted().await;
    let liquid = &asker.liquid;
    let note = asker.home.join("t3/t3-process.json");
    let now = std::fs::read_to_string(&note).unwrap();
    let set = |instance: Option<&str>| {
        let sql = "UPDATE routine SET instance = ?1 WHERE id = 'asked'";
        assert_eq!(store(&asker.home, ".").execute(sql, [instance]), Ok(1));
    };
    for unproven in [Some(&*now), Some("unreadable"), None] {
        set(unproven);
        let told = liquid.agent_routine_withdraw("asked").await;
        assert_eq!(told, Ok(RoutineStanding::Unknown), "{unproven:?}");
        let again = asker.ask(requested("asked")).await;
        assert!(again.is_err(), "{unproven:?}");
    }
    set(Some(&received));
    std::fs::remove_file(&note).unwrap();
    let unidentified = liquid.agent_routine_withdraw("asked").await;
    assert_eq!(unidentified, Ok(RoutineStanding::Unknown));
    assert_refused(asker.ask(requested("other")).await, "identify");
    std::fs::write(&note, &now).unwrap();
    assert!(t3_tasks(&asker.home).await.is_empty());
    stands(liquid, "asked", RoutineStanding::Untraced).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_requested_routine_that_may_have_run_is_never_sent_again() {
    let asker = Asker::new().await;
    let home = asker.home.clone();
    let soon = jiff::Timestamp::now() + jiff::SignedDuration::from_secs(12);
    let once = |id: &str| once_at(id, soon.to_string());
    let (fail, until) = tokio::sync::oneshot::channel();
    mutation::lose("ran", Loss::Answer);
    mutation::lose("removed", Loss::Answer);
    mutation::lose("never", Loss::Call);
    mutation::lose("refused", Loss::CallFailure);
    mutation::lose("failed", Loss::AnswerFailure(until));
    asker.ask(once("answered")).await.unwrap();
    for lost in [
        once("ran"),
        requested("removed"),
        requested("never"),
        requested("refused"),
    ] {
        assert!(asker.ask(lost).await.is_err());
    }
    stands(&asker.liquid, "ran", RoutineStanding::Unproven).await;
    let seen = async |ids: &[&str]| {
        settle("what T3 has is observed", async || {
            let mut seen = agents::baseline_tasks(&home);
            seen.sort_by_key(|task| task["id"].to_string());
            let seen: Vec<_> = seen.iter().map(|task| &task["id"]).collect();
            (seen == ids).then_some(())
        })
        .await;
    };
    seen(&["answered", "ran", "removed"]).await;
    asker.delete_task("removed").await;
    seen(&["answered", "ran"]).await;
    let ran = async {
        settle("T3 has it", async || {
            (t3_tasks(&home).await.len() == 3).then_some(())
        })
        .await;
        settle("the others ran and T3 removed them", async || {
            t3_tasks(&home).await.is_empty().then_some(())
        })
        .await;
        fail.send(()).unwrap();
    };
    let (failed, ()) = tokio::join!(asker.ask(once("failed")), ran);
    assert_refused(failed, "T3 failed");

    let refuses = async |asker: &Asker, lost: Option<RoutineStanding>| {
        for id in ["answered", "ran", "removed", "never", "refused", "failed"] {
            if let Some(lost) = lost {
                let removed = id == "answered";
                let expected = if removed {
                    RoutineStanding::Removed
                } else {
                    lost
                };
                stands(&asker.liquid, id, expected).await;
            }
            assert!(asker.ask(requested(id)).await.is_err(), "{id}");
        }
        assert!(t3_tasks(&home).await.is_empty());
        for id in ["answered", "ran", "failed"] {
            assert_eq!(asker.runs(&format!("Run {id} once.")).await, 1, "{id}");
        }
    };
    refuses(&asker, Some(RoutineStanding::Unknown)).await;
    let asker = asker.restarted().await;
    refuses(&asker, Some(RoutineStanding::Untraced)).await;
    let left = asker.liquid.agent_routine_leave("ran").await;
    assert_eq!(left, Ok(RoutineStanding::Untraced));
    let withdrawn = asker.liquid.agent_routine_withdraw("never").await;
    assert_eq!(withdrawn, Ok(RoutineStanding::Withdrawn));
    refuses(&asker.restarted().await, None).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_prepared_request_left_as_it_is_never_reaches_t3() {
    let asker = Asker::new().await;
    let liquid = &asker.liquid;
    liquid.agent_routine_prepare("asked").await.unwrap();
    stands(liquid, "asked", RoutineStanding::Unknown).await;
    let direct = asker.host.agent_routine_add("news-bot", requested("asked"));
    direct.await.unwrap();
    let left = liquid.agent_routine_leave("asked").await;
    assert_eq!(left, Ok(RoutineStanding::Unproven));
    asker.delete_task("asked").await;
    told(liquid, "asked", RoutineStanding::Kept).await;
    let late = liquid.agent_routine_request(&asker.agent.thread, requested("asked"));
    assert!(late.await.is_err());
    assert!(t3_tasks(&asker.home).await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_takes_along_the_requested_routines_liquid_can_prove() {
    let leaving = Leaving::new().await;
    let (home, liquid) = (&leaving.home, &leaving.liquid);
    mutation::lose("lost", Loss::Answer);
    for id in ["carried", "deleted", "replaced", "taken"] {
        leaving.ask(requested(id)).await.unwrap();
    }
    assert!(leaving.ask(requested("lost")).await.is_err());
    let tasks = async || {
        let tasks = t3_tasks(home).await.into_iter();
        let tasks = tasks.map(|task| (task["id"].as_str().unwrap().to_owned(), task));
        tasks.collect::<std::collections::BTreeMap<_, _>>()
    };
    let before = tasks().await;
    for id in ["deleted", "replaced", "taken"] {
        t3_call(home, "scheduledTasks.delete", json!({"id": id})).await;
    }
    let replacement = NewRoutine {
        id: Some("replaced".into()),
        ..every_hour("Replacement", "Read the replacement.")
    };
    let replacing = liquid.agent_routine_add("news-bot", replacement);
    replacing.await.unwrap();
    let mut direct = before["taken"].clone();
    direct["title"] = json!("Direct");
    t3_call(home, "scheduledTasks.upsert", direct).await;
    let live = tasks().await;
    for id in ["replaced", "taken"] {
        assert_ne!(live[id]["createdAt"], before[id]["createdAt"], "{id}");
    }
    let mut after = before["carried"].clone();
    after["prompt"] = json!("Read everything.");
    let kind = AgentChangeKind::RoutineChanged;
    let root = leaving.dir.path();
    hold(root, kind, Some(&before["carried"]), Some(&after));

    let id = depart(&leaving.link, &leaving.thread).await;
    let there = &leaving.link.b.1;
    moved_once(&leaving.link.a.1, there, &id).await;
    let mut arrived = t3_tasks(&leaving.there).await;
    arrived.sort_by_key(|task| task["title"].to_string());
    let arrived: Vec<_> = arrived.iter().map(|task| &task["title"]).collect();
    assert_eq!(arrived, ["Asked", "Replacement"]);
    let waiting = there.agent_changes("news-bot").await.unwrap();
    assert_eq!(waiting.len(), 1);
    assert!(waiting[0].held && !waiting[0].undone && waiting[0].applies);
    let offered = there.clone().for_liquid();
    let offered = offered.agent_arrived_routines("news-bot", false);
    assert_eq!(offered.await.unwrap().len(), 2);
    let kept = tasks().await;
    for id in ["carried", "replaced"] {
        assert_eq!(kept[id]["enabled"], false, "{id}");
    }
    for id in ["taken", "lost"] {
        for key in ["createdAt", "title", "prompt", "enabled", "threadId"] {
            assert_eq!(kept[id][key], live[id][key], "{id} {key}");
        }
    }
    let answers = async |liquid: &remote::Host| {
        for (id, expected) in [
            ("carried", RoutineStanding::Moved),
            ("deleted", RoutineStanding::Removed),
            ("replaced", RoutineStanding::Unproven),
            ("taken", RoutineStanding::Unproven),
            ("lost", RoutineStanding::Unproven),
        ] {
            told(liquid, id, expected).await;
        }
    };
    answers(liquid).await;
    answers(liquid).await;
    assert_eq!(tasks().await, kept);
    let (dir, _service, liquid) = leaving.restarted().await;
    answers(&liquid).await;
    let changes = handoff::count(&store(dir.path(), "a"), "agent_change");
    assert_eq!(changes, 0, "the change left with the routine");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_requested_routine_given_to_another_agent_moves_with_that_agent() {
    let leaving = Leaving::new().await;
    let (a, b) = (&leaving.link.a.1, &leaving.link.b.1);
    let root = leaving.dir.path().join("repo-a");
    let desk = NewAgent {
        name: Some("desk".into()),
        ..news_bot(&root)
    };
    let desk = a.agent_create(desk).await.unwrap();
    opened(&a.project(&root).await.unwrap(), &desk.thread).await;
    let ask = asked(&leaving.liquid, &desk.thread, requested("asked")).await;
    assert_eq!(ask, Ok(RoutineStanding::Unchanged));
    let mut task = t3_tasks(&leaving.home).await.remove(0);
    let created = task["createdAt"].clone();
    task["threadId"] = json!(leaving.thread.id());
    t3_call(&leaving.home, "scheduledTasks.upsert", task).await;
    settle("the routine is with the other agent", async || {
        (routines(a).await == ["Asked"]).then_some(())
    })
    .await;
    assert_eq!(t3_tasks(&leaving.home).await[0]["createdAt"], created);
    let id = depart(&leaving.link, &leaving.thread).await;
    settle("only the other agent leaves", async || {
        let agents = a.agents().await.ok()?;
        (agents.len() == 1 && agents[0].id == desk.id).then_some(())
    })
    .await;
    assert_eq!(b.agents().await.unwrap()[0].thread, id);
    assert_eq!(routines(b).await, ["Asked"]);
    stands(&leaving.liquid, "asked", RoutineStanding::Moved).await;
    let (_dir, _service, liquid) = leaving.restarted().await;
    stands(&liquid, "asked", RoutineStanding::Moved).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_requested_routine_is_told_as_moved_only_once_its_arrival_is_confirmed() {
    for reachable in [true, false] {
        let leaving = Leaving::new().await;
        let (root, a) = (leaving.dir.path(), &leaving.link.a.1);
        leaving.ask(requested("asked")).await.unwrap();
        let address = move_lost_once(root, &leaving.link, &leaving.thread, true, true).await;
        let before = a.agents().await.unwrap().remove(0);
        if reachable {
            let gone = json!({"id": "asked"});
            t3_call(&leaving.home, "scheduledTasks.delete", gone).await;
            told(&leaving.liquid, "asked", RoutineStanding::Unknown).await;
            point_at(root, &address);
            leaving.delete_thread().await;
            left(a).await;
            stands(&leaving.liquid, "asked", RoutineStanding::Moved).await;
            continue;
        }
        let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        point_at(root, &format!("ws://{}", silent.local_addr().unwrap()));
        leaving.delete_thread().await;
        replaced(a, &before).await;
        let gone = json!({"id": "asked"});
        t3_call(&leaving.home, "scheduledTasks.delete", gone).await;
        told(&leaving.liquid, "asked", RoutineStanding::Untraced).await;
        a.agent_remove("news-bot").await.unwrap();
        told(&leaving.liquid, "asked", RoutineStanding::Untraced).await;
        let (_dir, _service, liquid) = leaving.restarted().await;
        told(&liquid, "asked", RoutineStanding::Untraced).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_one_time_routine_whose_time_passed_on_the_way_arrives_switched_off() {
    let leaving = Leaving::new().await;
    let (root, link) = (leaving.dir.path(), &leaving.link);
    let once = NewRoutine {
        id: Some("asked".into()),
        ..once_in("Asked", 20)
    };
    let at = once.schedule.run_at.clone().unwrap();
    leaving.ask(once).await.unwrap();
    let (unreachable, address, id) = waiting_to_leave(root, link, &leaving.thread).await;
    leaving.delete_thread().await;
    assert!(seconds_from_now(0) < at, "it has not run yet");
    settle("the time of the routine passes", async || {
        (seconds_from_now(0) > at).then_some(())
    })
    .await;
    drop(unreachable);
    point_at(root, &address);
    moved_once(&link.a.1, &link.b.1, &id).await;
    are(&link.b.1, &[("Asked", false)]).await;
    assert_refused(start_all(&link.b.1).await, "Asked was not started");
    are(&link.b.1, &[("Asked", false)]).await;
    stands(&leaving.liquid, "asked", RoutineStanding::Moved).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_identified_connection_never_reaches_another_host() {
    let (one, other) = (fixture(), fixture());
    let (first, host) = start_service(&one.2).await;
    let (_second, there) = start_service(&other.2).await;
    let liquid = host.clone().for_liquid();
    let (here, held) = liquid.identified().await.unwrap();
    assert_eq!(here, host.environment_id().await.unwrap());
    held.agent_routine_prepare("asked").await.unwrap();
    first.stop().await;
    let file = |home: &Path| home.join("connection.json");
    std::fs::copy(file(&other.2), file(&one.2)).unwrap();
    let elsewhere = there.environment_id().await.unwrap();
    assert_ne!(elsewhere, here);
    assert_eq!(liquid.identified().await.unwrap().0, elsewhere);
    assert!(held.agent_routine_prepare("asked").await.is_err());
    let ask = held.agent_routine_request("thread", requested("asked"));
    assert!(ask.await.is_err());
    assert!(held.agent_routine_withdraw("asked").await.is_err());
    assert_eq!(handoff::count(&store(&other.2, "."), "routine"), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_requested_routine_is_liquids_own_from_its_creation_to_the_removal_of_its_agent() {
    let asker = Asker::new().await;
    let (home, liquid, agent) = (&asker.home, &asker.liquid, &asker.agent);
    asker.ask(requested("asked")).await.unwrap();
    let copy = t3_tasks(home).await.remove(0);
    let mut outside = copy.clone();
    outside.as_object_mut().unwrap().remove("id");
    t3_call(home, "scheduledTasks.upsert", outside).await;
    let arrived = liquid.agent_arrived_routines("news-bot", false).await;
    assert!(arrived.unwrap().is_empty(), "it was made here");
    let created_at = stamp_of(liquid, "asked").await;
    let removing = liquid.agent_routine_remove("news-bot", "asked", &created_at);
    removing.await.unwrap();
    let insert = "INSERT INTO agent_change (agent, thread, kind, before, created_ms)
                  VALUES (?1, ?2, '\"RoutineRemoved\"', ?3, 1)";
    let db = store(home, ".");
    let row = rusqlite::params![agent.id, agent.thread, copy.to_string()];
    db.execute(insert, row).unwrap();
    let change = db.last_insert_rowid();
    liquid.agent_undo("news-bot", change).await.unwrap();
    let again = t3_tasks(home).await;
    let again: Vec<_> = again.iter().filter(|task| task["id"] == "asked").collect();
    assert_eq!(again.len(), 1);
    assert_ne!(again[0]["createdAt"], copy["createdAt"]);
    stands(liquid, "asked", RoutineStanding::Unchanged).await;

    let asker = asker.restarted().await;
    let liquid = &asker.liquid;
    stands(liquid, "asked", RoutineStanding::Unchanged).await;
    assert!(asker.ask(requested("asked")).await.is_err(), "never twice");
    liquid.agent_remove("news-bot").await.unwrap();
    let kept = t3_tasks(&asker.home).await;
    assert_eq!(kept.len(), 1, "the routine from outside stays");
    assert_ne!(kept[0]["id"], "asked");
    stands(liquid, "asked", RoutineStanding::Removed).await;
}
