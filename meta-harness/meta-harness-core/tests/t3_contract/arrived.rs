use super::*;
use handoff::{depart, held, hold, in_t3, left, reviewed_bot};
use meta_harness_core::{ArrivedChoice, ArrivedRoutine};

const GONE: &str = "This routine is no longer available.";
const CHANGED: &str = "This routine changed. Check it again.";

struct Moved {
    link: Hosts,
    home: PathBuf,
    operator: remote::Host,
    liquid: remote::Host,
    _dir: tempdir::Dir,
}

async fn moved() -> Moved {
    let dir = tempdir::Dir::new();
    let (link, thread) = reviewed_bot(dir.path(), true, true).await;
    let source = link.a.1.clone().for_liquid();
    routine_added(&source, "Proposed", "Proposed", "Read.").await;
    let task = in_t3(&dir.path().join("a"), "Proposed").await.unwrap();
    let made = task["createdAt"].as_str().unwrap();
    let removed = source
        .agent_routine_remove("news-bot", "Proposed", made)
        .await;
    removed.unwrap();
    hold(dir.path(), AgentChangeKind::RoutineAdded, None, Some(&task));
    run_live(&thread, "runner").await.unwrap();
    wait(&thread, completed(2)).await;
    held(&link.a.1, "news-bot", 3).await;
    depart(&link, &thread).await;
    left(&link.a.1).await;
    let (operator, home) = (link.b.1.clone(), dir.path().join("b"));
    let agent = operator.agents().await.unwrap().remove(0);
    let project = operator.project(Path::new(&agent.root)).await.unwrap();
    let thread = project.open(&agent.thread).await.unwrap();
    wait(&thread, |s| {
        let ended = s.turns.iter();
        let ended = ended.filter(|turn| turn.status == TurnStatus::Completed);
        ended.count() == 2
    })
    .await;
    let full = Some(Permissions::FullAccess);
    let raised = operator.agent_update("news-bot", None, None, None, full, None);
    raised.await.unwrap();
    let mut outside = in_t3(&home, "Feeds").await.unwrap();
    outside.as_object_mut().unwrap().remove("id");
    outside["title"] = json!("Outside");
    outside["enabled"] = json!(true);
    t3_call(&home, "scheduledTasks.upsert", outside).await;
    Moved {
        liquid: operator.clone().for_liquid(),
        link,
        home,
        operator,
        _dir: dir,
    }
}

impl Moved {
    async fn offered(&self) -> Vec<ArrivedRoutine> {
        self.liquid
            .agent_arrived_routines("news-bot", false)
            .await
            .unwrap()
    }

    async fn one(&self, title: &str) -> Option<ArrivedRoutine> {
        let offered = self.offered().await.into_iter();
        offered
            .into_iter()
            .find(|offered| offered.routine.title == title)
    }

    async fn confirm(&self, chosen: &[ArrivedRoutine]) -> Result<(), String> {
        let chosen: Vec<_> = chosen.iter().map(choice).collect();
        let confirming = self
            .liquid
            .agent_confirm_routines("news-bot", &chosen, false);
        confirming.await
    }

    async fn managed(&self) -> Vec<String> {
        let routines = self.liquid.agent_routines("news-bot").await.unwrap();
        let mut titles: Vec<_> = routines.into_iter().map(|routine| routine.title).collect();
        titles.sort();
        titles
    }

    fn sql(&self, sql: &str) {
        handoff::store(&self.home, ".").execute_batch(sql).unwrap();
    }
}

fn choice(offered: &ArrivedRoutine) -> ArrivedChoice {
    ArrivedChoice {
        id: offered.routine.id.clone(),
        created_at: offered.routine.created_at.clone(),
        version: offered.version.clone(),
    }
}

fn titles(offered: &[ArrivedRoutine]) -> Vec<(&str, bool)> {
    let titles = offered.iter();
    let titles = titles.map(|offered| (&*offered.routine.title, offered.proposed));
    let mut titles: Vec<_> = titles.collect();
    titles.sort();
    titles
}

#[tokio::test(flavor = "multi_thread")]
async fn liquid_manages_arrived_routines_only_once_they_are_confirmed() {
    let moved = moved().await;
    let offered = moved.offered().await;
    let all = [
        ("Feeds", false),
        ("Instructor", false),
        ("Proposed", true),
        ("Runner", false),
    ];
    assert_eq!(titles(&offered), all);
    for offered in &offered {
        assert_eq!(offered.model.as_ref(), Some(&model()));
        assert!(!offered.prompt.is_empty());
    }
    assert!(moved.managed().await.is_empty());
    for change in moved.liquid.agent_changes("news-bot").await.unwrap() {
        assert!(change.outside_liquid && !change.applies);
        let applied = moved.liquid.agent_apply("news-bot", change.id).await;
        assert!(applied.is_err());
    }
    let chosen: Vec<_> = offered.iter().map(choice).collect();
    let refused = moved
        .operator
        .agent_confirm_routines("news-bot", &chosen, false);
    assert!(refused.await.is_err());
    assert_eq!(moved.offered().await, offered);

    let before = t3_tasks(&moved.home).await;
    for _ in 0..2 {
        moved.confirm(&offered).await.unwrap();
        assert_eq!(t3_tasks(&moved.home).await, before);
        assert!(moved.offered().await.is_empty());
        assert_eq!(moved.managed().await, ["Feeds", "Instructor", "Runner"]);
    }
    let managed = "SELECT count(*) FROM liquid_agent";
    let store = handoff::store(&moved.home, ".");
    let managed: i64 = store.query_row(managed, [], |row| row.get(0)).unwrap();
    assert_eq!(managed, 0);

    let changes = moved.liquid.agent_changes("news-bot").await.unwrap();
    assert_eq!(changes.len(), 2);
    let mut feeds = in_t3(&moved.home, "Feeds").await.unwrap();
    assert_eq!(feeds["runtimeMode"], "full-access");
    for change in &changes {
        assert!(!change.outside_liquid);
        let proposed = change.kind == AgentChangeKind::RoutineAdded;
        assert_eq!(change.applies, proposed, "{change:?}");
        let applied = moved.liquid.agent_apply("news-bot", change.id).await;
        assert_eq!(applied.is_ok(), proposed, "{applied:?}");
        let again = moved.liquid.agent_apply("news-bot", change.id).await;
        assert!(again.is_err());
    }
    let tasks = t3_tasks(&moved.home).await;
    let made = tasks.iter().filter(|task| task["title"] == "Proposed");
    assert_eq!(made.count(), 1);
    feeds = in_t3(&moved.home, "Feeds").await.unwrap();
    assert_eq!(feeds["prompt"], "Read.");
    let now = ["Feeds", "Instructor", "Proposed", "Runner"];
    assert_eq!(moved.managed().await, now);
    assert_eq!(tasks.len(), 5);

    moved.link.b.0.stop().await;
    let (_service, again) = start_service(&moved.home).await;
    let liquid = again.for_liquid();
    let left = liquid
        .agent_arrived_routines("news-bot", false)
        .await
        .unwrap();
    assert!(left.is_empty());
    let routines = liquid.agent_routines("news-bot").await.unwrap();
    assert_eq!(routines.len(), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_task_from_outside_liquid_is_managed_only_once_a_person_takes_exactly_it_over() {
    let moved = moved().await;
    let outside = || moved.liquid.agent_arrived_routines("news-bot", true);
    let before = t3_tasks(&moved.home).await;
    let offered = outside().await.unwrap();
    assert_eq!(titles(&offered), [("Outside", false)]);
    assert!(moved.managed().await.is_empty());

    let chosen = [choice(&offered[0])];
    let direct = moved
        .operator
        .agent_confirm_routines("news-bot", &chosen, true);
    assert!(direct.await.is_err());
    let feeds = [choice(&moved.one("Feeds").await.unwrap())];
    for (chosen, reason) in [
        (&feeds, GONE),
        (
            &[ArrivedChoice {
                version: "old".into(),
                ..chosen[0].clone()
            }],
            CHANGED,
        ),
    ] {
        let refused = moved
            .liquid
            .agent_confirm_routines("news-bot", chosen, true);
        assert_eq!(refused.await.unwrap_err(), reason);
    }
    assert!(moved.managed().await.is_empty());
    let taken = moved
        .liquid
        .agent_confirm_routines("news-bot", &chosen, true);
    taken.await.unwrap();
    assert_eq!(moved.managed().await, ["Outside"]);
    assert!(outside().await.unwrap().is_empty());
    assert_eq!(t3_tasks(&moved.home).await, before);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_confirmation_counts_only_for_what_was_shown() {
    let moved = moved().await;
    let offered = moved.offered().await;
    let stale = offered.clone();
    let mut feeds = in_t3(&moved.home, "Feeds").await.unwrap();
    feeds["prompt"] = json!("Read something else.");
    t3_call(&moved.home, "scheduledTasks.upsert", feeds).await;
    assert_eq!(moved.confirm(&stale).await.unwrap_err(), CHANGED);
    assert!(moved.managed().await.is_empty());

    let instructor = in_t3(&moved.home, "Instructor").await.unwrap();
    let gone = json!({"id": instructor["id"]});
    t3_call(&moved.home, "scheduledTasks.delete", gone).await;
    t3_call(&moved.home, "scheduledTasks.upsert", instructor).await;
    assert!(moved.one("Instructor").await.is_none());
    let old = stale.iter().find(|old| old.routine.title == "Instructor");
    let mut old = old.unwrap().clone();
    let runner = moved.one("Runner").await.unwrap();
    let pair = [runner.clone(), old.clone()];
    assert_eq!(moved.confirm(&pair).await.unwrap_err(), GONE);
    let live = in_t3(&moved.home, "Instructor").await.unwrap();
    old.routine.created_at = live["createdAt"].as_str().unwrap().into();
    assert_eq!(moved.confirm(&[old]).await.unwrap_err(), GONE);

    let outside = in_t3(&moved.home, "Outside").await.unwrap();
    let mut foreign = runner.clone();
    foreign.routine.id = outside["id"].as_str().unwrap().into();
    foreign.routine.created_at = outside["createdAt"].as_str().unwrap().into();
    assert_eq!(moved.confirm(&[foreign]).await.unwrap_err(), GONE);

    let proposed = moved.one("Proposed").await.unwrap();
    let changes = moved.operator.agent_changes("news-bot").await.unwrap();
    let kind = AgentChangeKind::RoutineAdded;
    let review = changes.iter().find(|change| change.kind == kind).unwrap();
    let closed = moved.operator.agent_undo("news-bot", review.id).await;
    closed.unwrap();
    assert!(moved.one("Proposed").await.is_none());
    assert_eq!(moved.confirm(&[proposed]).await.unwrap_err(), GONE);
    assert!(moved.managed().await.is_empty());

    moved.sql(
        "CREATE TRIGGER refuse_owner BEFORE UPDATE ON routine
         WHEN (SELECT count(*) FROM routine WHERE manager = 'liquid') > 0
         BEGIN SELECT RAISE(ABORT, 'refused'); END;",
    );
    let feeds = moved.one("Feeds").await.unwrap();
    let both = [runner.clone(), feeds];
    assert!(moved.confirm(&both).await.is_err());
    assert!(moved.managed().await.is_empty());
    moved.sql("DROP TRIGGER refuse_owner");

    moved.confirm(&both).await.unwrap();
    assert_eq!(moved.managed().await, ["Feeds", "Runner"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_confirmation_lifts_no_restriction_and_follows_a_fresh_thread() {
    let moved = moved().await;
    let supervised = Some(Permissions::Supervised);
    let lowered = moved
        .operator
        .agent_update("news-bot", None, None, None, supervised, None);
    let agent = lowered.await.unwrap();
    let offered = moved.offered().await;
    let permissions = offered.iter().filter(|offered| !offered.proposed);
    for offered in permissions {
        assert_eq!(offered.permissions, Permissions::Supervised);
    }
    let before = t3_tasks(&moved.home).await;
    moved.confirm(&offered).await.unwrap();
    assert_eq!(t3_tasks(&moved.home).await, before);
    assert_eq!(moved.managed().await, ["Feeds", "Instructor", "Runner"]);
    let agent_now = moved.operator.agents().await.unwrap().remove(0);
    assert_eq!(agent_now.permissions, Permissions::Supervised);
    for change in moved.liquid.agent_changes("news-bot").await.unwrap() {
        assert!(change.held && !change.applies);
        let applied = moved.liquid.agent_apply("news-bot", change.id).await;
        assert!(applied.unwrap_err().contains("Full Access"));
    }
    moved.sql("UPDATE routine SET manager = 'host'");

    let full = Some(Permissions::FullAccess);
    let raised = moved
        .operator
        .agent_update("news-bot", None, None, None, full, None);
    raised.await.unwrap();
    let mut runner = in_t3(&moved.home, "Runner").await.unwrap();
    runner["runtimeMode"] = json!("approval-required");
    t3_call(&moved.home, "scheduledTasks.upsert", runner).await;
    let earlier = moved.one("Feeds").await.unwrap();
    let project = moved.operator.project(Path::new(&agent.root)).await;
    let project = project.unwrap();
    deleted::delete(&project, &agent.thread).await;
    let next = deleted::replaced(&moved.operator, &agent).await;
    assert_eq!(moved.confirm(&[earlier]).await.unwrap_err(), GONE);
    let offered = moved.offered().await;
    assert_eq!(offered.len(), 4);
    moved.confirm(&offered).await.unwrap();
    let runner = in_t3(&moved.home, "Runner").await.unwrap();
    assert_eq!(runner["runtimeMode"], "approval-required");
    let thread = moved.liquid.project(Path::new(&agent.root)).await.unwrap();
    let thread = thread.open(&next.thread).await.unwrap();
    let run = run_live(&thread, runner["id"].as_str().unwrap()).await;
    assert!(run.unwrap_err().contains("Full Access"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_visited_thread_that_moved_keeps_its_permissions_and_runs_its_routines() {
    use meta_harness_core::TaskChange;
    let moved = moved().await;
    moved.confirm(&moved.offered().await).await.unwrap();
    let agent = moved.liquid.agents().await.unwrap().remove(0);
    let project = moved.liquid.project(Path::new(&agent.root)).await.unwrap();
    let thread = project.open(&agent.thread).await.unwrap();
    let model = thread.model().await.unwrap();
    assert!(model.is_some());
    let visited = async |mode: Permissions| {
        thread.visit().await.unwrap();
        for _ in 0..10 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert_eq!(thread.permissions().await.unwrap(), Some(mode));
            assert_eq!(thread.model().await.unwrap(), model);
        }
    };
    visited(Permissions::FullAccess).await;

    let feeds = in_t3(&moved.home, "Feeds").await.unwrap();
    let id = feeds["id"].as_str().unwrap();
    let created = feeds["createdAt"].as_str().unwrap();
    let enabled = async || in_t3(&moved.home, "Feeds").await.unwrap()["enabled"].clone();
    for on in [false, true] {
        let change = TaskChange::Enabled(on);
        moved.liquid.change_task(id, created, change).await.unwrap();
        assert_eq!(enabled().await, on);
    }
    for on in [false, true] {
        thread
            .set_automation_enabled(id, created, on)
            .await
            .unwrap();
        assert_eq!(enabled().await, on);
    }
    let turns = thread.turns().await.unwrap().len();
    thread.run_automation_now(id, created).await.unwrap();
    settle("the routine starts a turn", async || {
        (thread.turns().await.unwrap().len() > turns).then_some(())
    })
    .await;
    wait(&thread, |state| {
        let mut turns = state.turns.iter();
        turns.all(|turn| turn.status == TurnStatus::Completed)
    })
    .await;

    let lowered = Some(Permissions::Supervised);
    let lowering = moved
        .operator
        .agent_update("news-bot", None, None, None, lowered, None);
    lowering.await.unwrap();
    thread
        .set_automation_enabled(id, created, false)
        .await
        .unwrap();
    visited(Permissions::Supervised).await;
    let on = moved
        .liquid
        .change_task(id, created, TaskChange::Enabled(true))
        .await;
    assert_refused(on, "Full Access");
    let on = thread.set_automation_enabled(id, created, true).await;
    assert_refused(on, "Full Access");
    let run = thread.run_automation_now(id, created).await;
    assert_refused(run, "Full Access");
    assert_eq!(enabled().await, false);
}

#[tokio::test(flavor = "multi_thread")]
async fn arrived_routines_run_only_after_a_person_starts_exactly_what_was_shown() {
    let moved = moved().await;
    let on = async |home: &Path| {
        let tasks = t3_tasks(home).await.into_iter();
        let on = tasks.filter(|task| task["enabled"] == true);
        let mut on: Vec<_> = on.map(|task| task["title"].clone()).collect();
        on.sort_by_key(ToString::to_string);
        on
    };
    let source = moved.home.with_file_name("a");
    assert_eq!(on(&moved.home).await, ["Outside"]);
    assert!(on(&source).await.is_empty());
    let offered = moved.offered().await;
    let waits = offered.iter().filter(|offered| offered.starts);
    let waits: Vec<_> = waits.map(|offered| &*offered.routine.title).collect();
    assert_eq!(waits, ["Feeds", "Instructor", "Runner"]);
    let start = async |host: &remote::Host, chosen: &[ArrivedChoice]| {
        host.agent_start_routines("news-bot", chosen).await
    };

    let feeds = choice(&moved.one("Feeds").await.unwrap());
    let old = ArrivedChoice {
        version: "old".into(),
        ..feeds.clone()
    };
    assert_eq!(start(&moved.liquid, &[old]).await.unwrap_err(), CHANGED);
    let outside = moved.liquid.agent_arrived_routines("news-bot", true).await;
    let outside = choice(&outside.unwrap()[0]);
    assert_eq!(start(&moved.liquid, &[outside]).await.unwrap_err(), GONE);
    let mut supervised = in_t3(&moved.home, "Runner").await.unwrap();
    supervised["runtimeMode"] = json!("approval-required");
    t3_call(&moved.home, "scheduledTasks.upsert", supervised).await;
    let runner = choice(&moved.one("Runner").await.unwrap());
    let refused = start(&moved.liquid, std::slice::from_ref(&runner)).await;
    assert_refused(refused, "Full Access");
    assert_eq!(on(&moved.home).await, ["Outside"]);
    assert!(moved.managed().await.is_empty());

    start(&moved.liquid, &[feeds]).await.unwrap();
    assert_eq!(on(&moved.home).await, ["Feeds", "Outside"]);
    assert_eq!(moved.managed().await, ["Feeds"]);
    start(&moved.operator, &[runner]).await.unwrap();
    assert_eq!(on(&moved.home).await, ["Feeds", "Outside", "Runner"]);
    assert_eq!(moved.managed().await, ["Feeds"]);
    let instructor = moved.one("Instructor").await.unwrap();
    assert!(instructor.starts);
    moved.confirm(&[instructor]).await.unwrap();
    assert_eq!(on(&moved.home).await, ["Feeds", "Outside", "Runner"]);
    assert!(moved.one("Instructor").await.is_none(), "it stays paused");
    assert!(on(&source).await.is_empty());
}
