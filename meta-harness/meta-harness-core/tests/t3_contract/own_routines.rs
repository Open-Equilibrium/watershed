use super::*;
use meta_harness_core::harness::mutation::{self, Loss};
use meta_harness_core::{RoutineStanding, TaskSetup};

const FEEDS: &str = "feeds";
const DIRECT: &str = "Direct";

struct Case {
    _service: Service,
    home: PathBuf,
    owner: remote::Host,
    direct: remote::Host,
    liquid: remote::Host,
    edit: AgentChange,
    _dir: tempdir::Dir,
}

impl Case {
    async fn run(managed: bool, by_routine: bool) -> Self {
        let (_dir, repo, home) = fixture();
        let (_service, direct) = start_service(&home).await;
        let liquid = direct.clone().for_liquid();
        let owner = if managed { &liquid } else { &direct }.clone();
        let thread = employed(&owner, &repo).await.1;
        let add = async |id: &str, title, prompt| {
            routine_added(&owner, id, title, prompt).await;
        };
        add(FEEDS, "Feeds", "Read.").await;
        if by_routine {
            add("runner", "Runner", "rewrite-and-add-task").await;
            run_live(&thread, "runner").await.unwrap();
        } else {
            tell(&thread, "rewrite-and-add-task").await;
        }
        let seen = wait(&thread, completed(2)).await;
        let accepted = seen.transcript.iter().any(|item| item.text == "Scheduled.");
        assert!(accepted, "T3 accepts both tool calls");
        let edit = settle("the edit is recorded", async || {
            let changes = owner.agent_changes("news-bot").await.unwrap();
            let mut changes = changes.into_iter();
            changes.find(|change| {
                change.kind == AgentChangeKind::RoutineChanged && !change.outside_liquid
            })
        })
        .await;
        assert_eq!(edit.held, by_routine);
        Self {
            _service,
            home,
            owner,
            direct,
            liquid,
            edit,
            _dir,
        }
    }

    async fn task(&self, key: &str, value: &str) -> Option<serde_json::Value> {
        let mut tasks = t3_tasks(&self.home).await.into_iter();
        tasks.find(|task| task[key] == value)
    }

    async fn feeds_read(&self, prompt: &str) {
        settle("the prompt of the first routine", async || {
            let task = self.task("id", FEEDS).await?;
            (task["prompt"] == prompt).then_some(())
        })
        .await;
    }

    async fn addition(&self) -> AgentChange {
        settle("the addition is recorded", async || {
            let changes = self.direct.agent_changes("news-bot").await.unwrap();
            let mut changes = changes.into_iter();
            changes.find(|change| change.kind == AgentChangeKind::RoutineAdded)
        })
        .await
    }

    async fn liquid_lists(&self, expected: &[&str]) {
        let routines = self.liquid.agent_routines("news-bot").await.unwrap();
        let mut routines: Vec<_> = routines.into_iter().map(|routine| routine.id).collect();
        routines.sort();
        assert_eq!(routines, expected);
        self.liquid_tasks(expected).await;
    }

    async fn liquid_tasks(&self, expected: &[&str]) {
        let tasks = self
            .liquid
            .watch_scheduled_tasks()
            .await
            .unwrap()
            .current()
            .tasks;
        let mut tasks: Vec<_> = tasks.into_iter().map(|task| task.automation.id).collect();
        tasks.sort();
        assert_eq!(tasks, expected);
    }

    async fn only_direct_outlives_its_agent(&self) {
        let direct = self.task("title", DIRECT).await.unwrap();
        self.owner.agent_remove("news-bot").await.unwrap();
        assert_eq!(t3_tasks(&self.home).await, [direct]);
    }

    async fn directly_listed(&self) -> bool {
        let routines = self.direct.agent_routines("news-bot").await.unwrap();
        routines.iter().any(|routine| routine.title == DIRECT)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn in_a_persons_turn_liquid_tracks_only_its_own_routine() {
    let case = Case::run(true, false).await;
    let thread = case.owner.agents().await.unwrap().remove(0).thread;
    let added = case.task("title", DIRECT).await.unwrap();
    assert_eq!(added["threadId"], thread);
    assert!(case.directly_listed().await);
    case.liquid_lists(&[FEEDS]).await;

    case.feeds_read("Read everything.").await;
    case.owner
        .agent_undo("news-bot", case.edit.id)
        .await
        .unwrap();
    case.feeds_read("Read.").await;

    case.owner.agent_remove("news-bot").await.unwrap();
    assert!(case.task("id", FEEDS).await.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn in_a_routine_run_liquid_holds_the_edit_of_its_own_routine() {
    let case = Case::run(true, true).await;
    case.feeds_read("Read.").await;
    case.liquid_lists(&[FEEDS, "runner"]).await;

    case.owner
        .agent_apply("news-bot", case.edit.id)
        .await
        .unwrap();
    case.feeds_read("Read everything.").await;
    case.liquid_lists(&[FEEDS, "runner"]).await;

    case.owner.agent_remove("news-bot").await.unwrap();
    assert!(case.task("id", FEEDS).await.is_none());
    assert!(case.task("id", "runner").await.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn outside_liquid_an_agents_new_task_is_logged_and_outlives_it() {
    let case = Case::run(false, false).await;
    let addition = case.addition().await;
    assert!(!addition.held);
    assert!(case.directly_listed().await);
    case.liquid_lists(&[]).await;
    case.only_direct_outlives_its_agent().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn outside_liquid_a_routine_added_by_a_routine_waits_for_approval() {
    let case = Case::run(false, true).await;
    let addition = case.addition().await;
    assert!(addition.held);
    settle("the held routine is taken back", async || {
        case.task("title", DIRECT).await.is_none().then_some(())
    })
    .await;
    case.feeds_read("Read.").await;

    case.owner
        .agent_apply("news-bot", addition.id)
        .await
        .unwrap();
    assert!(case.directly_listed().await);
    case.liquid_lists(&[]).await;
    case.only_direct_outlives_its_agent().await;
}

pub(super) fn assert_neutral(change: &AgentChange, held: bool) {
    assert!(change.outside_liquid);
    assert_eq!(change.held, held);
    assert_eq!(change.kind, AgentChangeKind::RoutineChanged);
    assert_eq!((&change.before, &change.after), (&None, &None));
    assert!(change.routine.is_none(), "nothing to run now");
}

pub(super) async fn notices(liquid: &remote::Host, count: usize) -> Vec<AgentChange> {
    settle("the routines outside Liquid are noticed", async || {
        let changes = liquid.agent_changes("news-bot").await.unwrap();
        let told = json!(changes).to_string();
        assert!(!told.contains("Direct") && !told.contains("Outside") && !told.contains("Check."));
        let external = changes.into_iter().filter(|change| change.outside_liquid);
        let external: Vec<_> = external.collect();
        (external.len() == count).then_some(external)
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn liquid_only_hears_that_a_routine_outside_it_was_added_or_edited() {
    for (managed, by_routine) in [(true, false), (true, true), (false, false), (false, true)] {
        let case = Case::run(managed, by_routine).await;
        let held = by_routine;
        let told = notices(&case.liquid, if managed { 1 } else { 2 }).await;
        let before = t3_tasks(&case.home).await.len();
        for change in &told {
            assert_neutral(change, held);
            let apply = case.liquid.agent_apply("news-bot", change.id).await;
            assert!(apply.is_err());
            let closed = case.liquid.agent_undo("news-bot", change.id).await;
            assert_eq!(closed.is_ok(), held);
        }
        assert_eq!(case.directly_listed().await, !held);
        assert_eq!(t3_tasks(&case.home).await.len(), before);
        let direct = case.direct.agent_changes("news-bot").await.unwrap();
        assert!(direct.iter().all(|change| !change.outside_liquid));
        assert!(direct.iter().all(|change| change.routine.is_some()));
        assert_eq!(direct.len(), 2);
        if managed {
            let own = case.liquid.agent_changes("news-bot").await.unwrap();
            let own = own
                .into_iter()
                .find(|change| !change.outside_liquid)
                .unwrap();
            assert!(direct.contains(&own));
        }

        let Case {
            _dir,
            _service: service,
            home,
            ..
        } = case;
        service.stop().await;
        let (_service, direct) = start_service(&home).await;
        let kept = notices(&direct.for_liquid(), told.len()).await;
        assert!(kept.iter().all(|change| change.undone == held));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn liquid_only_hears_of_a_removal_in_a_turn_not_of_edits_between_turns() {
    for (managed, by_routine) in [(true, false), (true, true), (false, false), (false, true)] {
        let (_dir, repo, home) = fixture();
        let (_service, direct) = start_service(&home).await;
        let liquid = direct.clone().for_liquid();
        let owner = if managed { &liquid } else { &direct };
        let thread = employed(owner, &repo).await.1;
        let outside = every_hour("Outside", "Check.");
        let outside = direct.agent_routine_add("news-bot", outside).await.unwrap();
        let paused = TaskChange::Enabled(false);
        let made = stamp_of(&direct, &outside.id).await;
        let paused = direct.change_task(&outside.id, &made, paused);
        paused.await.unwrap();
        tell(&thread, "instruct").await;
        wait(&thread, completed(2)).await;
        settle("the second turn is reviewed", async || {
            let changes = owner.agent_changes("news-bot").await.unwrap();
            (!changes.is_empty()).then_some(())
        })
        .await;
        notices(&liquid, 0).await;

        if by_routine {
            routine_added(owner, "runner", "Runner", "instruct-and-remove-task").await;
            run_live(&thread, "runner").await.unwrap();
        } else {
            tell(&thread, "instruct-and-remove-task").await;
        }
        let seen = wait(&thread, completed(3)).await;
        assert!(seen.transcript.iter().any(|item| item.text == "Removed."));
        let told = notices(&liquid, 1).await;
        assert_neutral(&told[0], by_routine);
        assert_eq!(told[0].turn, Some(3));
        settle("a routine's removal is taken back", async || {
            let mut tasks = t3_tasks(&home).await.into_iter();
            (tasks.any(|task| task["title"] == "Outside") == by_routine).then_some(())
        })
        .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_one_time_routine_t3_removed_after_its_run_is_no_change() {
    for managed in [true, false] {
        let (_dir, repo, home) = fixture();
        let (_service, direct) = start_service(&home).await;
        let liquid = direct.clone().for_liquid();
        let owner = if managed { &liquid } else { &direct };
        let thread = employed(owner, &repo).await.1;
        let once = deleted::once_in("Outside", 3);
        direct.agent_routine_add("news-bot", once).await.unwrap();
        wait(&thread, completed(2)).await;
        settle("T3 removes the routine", async || {
            t3_tasks(&home).await.is_empty().then_some(())
        })
        .await;
        tell(&thread, "instruct").await;
        wait(&thread, completed(3)).await;
        settle("the turn is reviewed", async || {
            let changes = direct.agent_changes("news-bot").await.unwrap();
            let said = |change: &AgentChange| change.kind == AgentChangeKind::Instructions;
            changes.iter().any(said).then_some(())
        })
        .await;
        notices(&liquid, 0).await;
        assert_eq!(direct.agent_changes("news-bot").await.unwrap().len(), 1);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_held_change_without_a_creation_time_can_only_be_dismissed_in_liquid() {
    let (_dir, repo, home) = fixture();
    let (_service, direct) = start_service(&home).await;
    let liquid = direct.for_liquid();
    employed(&liquid, &repo).await;
    routine_added(&liquid, "own", "Outside", "Check.").await;
    let before = t3_tasks(&home).await;
    let mut pending = before[0].clone();
    pending.as_object_mut().unwrap().remove("createdAt");
    let store = handoff::store(&home, ".");
    let insert = "INSERT INTO agent_change
        (agent, thread, turn, kind, before, after, created_ms, held)
        SELECT id, thread, 1, ?1, NULL, ?2, 0, 1 FROM agent_profile";
    let kind = json!(AgentChangeKind::RoutineAdded).to_string();
    let pending = rusqlite::params![kind, pending.to_string()];
    store.execute(insert, pending).unwrap();
    let told = notices(&liquid, 1).await.remove(0);
    assert_neutral(&told, true);
    assert!(liquid.agent_apply("news-bot", told.id).await.is_err());
    liquid.agent_undo("news-bot", told.id).await.unwrap();
    assert!(notices(&liquid, 1).await[0].undone);
    assert_eq!(t3_tasks(&home).await, before);
}

async fn with_a_task_from_t3(
    managed: bool,
) -> (
    tempdir::Dir,
    Service,
    PathBuf,
    remote::Host,
    remote::Project,
    Agent,
) {
    let (dir, repo, home) = fixture();
    let (service, direct) = start_service(&home).await;
    let liquid = direct.clone().for_liquid();
    let owner = if managed { &liquid } else { &direct };
    owner.agent_create(news_bot(&repo)).await.unwrap();
    let agent = owner.agents().await.unwrap().remove(0);
    let project = owner.project(&repo).await.unwrap();
    let thread = project.open(&agent.thread).await.unwrap();
    wait(&thread, completed(1)).await;
    for (host, id) in [(&liquid, "own"), (owner, "runner")] {
        routine_added(host, id, id, "instruct").await;
    }
    let mut outside = t3_tasks(&home).await.remove(0);
    outside.as_object_mut().unwrap().remove("id");
    outside["title"] = json!("Outside");
    t3_call(&home, "scheduledTasks.upsert", outside).await;
    settle("the task from T3 is observed", async || {
        (agents::baseline_tasks(&home).len() == 3).then_some(())
    })
    .await;
    (dir, service, home, direct, project, agent)
}

async fn on_thread(home: &Path, thread: &str) -> Vec<String> {
    let tasks = t3_tasks(home).await.into_iter();
    let titles = tasks.filter(|task| task["threadId"] == thread);
    let mut titles: Vec<_> = titles
        .map(|task| task["title"].as_str().unwrap().to_owned())
        .collect();
    titles.sort();
    titles
}

#[tokio::test(flavor = "multi_thread")]
async fn a_task_from_t3_stays_when_its_agent_goes_on_in_a_fresh_thread() {
    for managed in [true, false] {
        let (_dir, _service, home, direct, project, agent) = with_a_task_from_t3(managed).await;
        let liquid = direct.clone().for_liquid();
        let first = project.open(&agent.thread).await.unwrap();
        let outside = async || {
            let mut tasks = t3_tasks(&home).await;
            tasks.retain(|task| task["title"] == "Outside");
            tasks
        };
        let before = outside().await;
        let mut fresh = task_with(&home, "id", "own").await.unwrap();
        fresh["threadMode"] = json!("fresh_session");
        t3_call(&home, "scheduledTasks.upsert", fresh).await;
        for (id, other) in [("own", "runner"), ("runner", "own")] {
            let pause = json!({"id": other, "enabled": false});
            mutation::lose(id, Loss::CallAfter("scheduledTasks.setEnabled", pause));
        }
        tell(&first, "fill").await;
        let second = deleted::replaced(&direct, &agent).await;
        assert_eq!(on_thread(&home, &second.thread).await, ["own", "runner"]);
        for task in t3_tasks(&home).await {
            assert_eq!(task["enabled"], task["title"] == "Outside", "{task}");
            let fresh = task["threadMode"] == "fresh_session";
            assert_eq!(fresh, task["title"] == "own", "{task}");
        }
        assert_eq!(outside().await, before);

        let next = project.open(&second.thread).await.unwrap();
        wait(&next, completed(1)).await;
        run_live(&next, "runner").await.unwrap();
        wait(&next, completed(2)).await;
        settle("the routine's run is reviewed", async || {
            let changes = direct.agent_changes("news-bot").await.unwrap();
            changes.into_iter().find(|change| change.held)
        })
        .await;
        notices(&liquid, usize::from(!managed)).await;
        assert_eq!(outside().await, before);

        deleted::delete(&project, &second.thread).await;
        let third = deleted::replaced(&direct, &second).await;
        assert_eq!(on_thread(&home, &third.thread).await, ["own", "runner"]);
        assert_eq!(outside().await, before);
        notices(&liquid, usize::from(!managed)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_switch_whose_two_records_differ_never_ends_without_its_routines() {
    let (_dir, _service, home, direct, project, agent) = with_a_task_from_t3(true).await;
    let store = handoff::store(&home, ".");
    let run = |sql: &str| store.execute_batch(sql).unwrap();
    run("CREATE TABLE kept AS SELECT * FROM agent_thread;
         DELETE FROM agent_thread; UPDATE agent_profile SET previous = thread;");
    let refused = direct
        .agent_routine_add("news-bot", every_hour("Refused", "Check."))
        .await
        .is_err();
    run("INSERT INTO agent_thread SELECT * FROM kept; UPDATE agent_profile SET previous = NULL;");
    deleted::delete(&project, &agent.thread).await;
    let next = deleted::replaced(&direct, &agent).await;
    let returned = on_thread(&home, &next.thread).await;
    assert_eq!((refused, returned.join(" ")), (true, "own runner".into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_routine_made_again_without_an_answer_stays_unfinished_and_untouched() {
    let (_dir, service, home, direct, project, agent) = with_a_task_from_t3(true).await;
    mutation::lose("own", Loss::Answer);
    deleted::delete(&project, &agent.thread).await;
    let own = async || {
        let mut tasks = t3_tasks(&home).await.into_iter();
        tasks.find(|task| task["id"] == "own" && task["threadId"] != *agent.thread)
    };
    let made = settle("T3 makes the routine again", &own).await;
    drop((project, direct));
    service.stop().await;

    let (_service, direct) = start_service(&home).await;
    let liquid = direct.clone().for_liquid();
    let later = every_hour("Later", "Check.");
    let refused = direct.agent_routine_add("news-bot", later).await.is_err();
    let list = liquid.watch_scheduled_tasks().await.unwrap().current();
    let unfinished = list.may_miss.first().map(|missing| missing.unfinished);
    assert_eq!((refused, unfinished), (true, Some(true)));
    assert_eq!(own().await, Some(made));
    t3_call(&home, "scheduledTasks.delete", json!({"id": "own"})).await;
    let next = deleted::replaced(&direct, &agent).await;
    assert_eq!(on_thread(&home, &next.thread).await, ["own", "runner"]);
    let list = liquid.watch_scheduled_tasks().await.unwrap().current();
    assert_eq!((list.tasks.len(), list.may_miss.len()), (2, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_task_from_t3_ends_with_its_deleted_thread_and_is_not_made_again() {
    for managed in [true, false] {
        let (_dir, _service, home, direct, project, agent) = with_a_task_from_t3(managed).await;
        deleted::delete(&project, &agent.thread).await;
        let next = deleted::replaced(&direct, &agent).await;
        assert_eq!(on_thread(&home, &next.thread).await, ["own", "runner"]);
        assert_eq!(t3_tasks(&home).await.len(), 2);
        let told = notices(&direct.clone().for_liquid(), 1).await;
        assert_neutral(&told[0], false);
        assert_eq!(told[0].turn, None);
        assert!(direct.agent_undo("news-bot", told[0].id).await.is_err());
        assert_eq!(on_thread(&home, &next.thread).await, ["own", "runner"]);
        assert_eq!(t3_tasks(&home).await.len(), 2);
    }
}

fn hold(home: &Path, kind: AgentChangeKind, before: &str, after: Option<&str>) -> i64 {
    let store = handoff::store(home, ".");
    let insert = "INSERT INTO agent_change
        (agent, thread, turn, kind, before, after, created_ms, held)
        SELECT id, thread, 1, ?1, ?2, ?3, 0, 1 FROM agent_profile";
    let row = rusqlite::params![json!(kind).to_string(), before, after];
    store.execute(insert, row).unwrap();
    store.last_insert_rowid()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_direct_task_follows_its_agents_permissions_only_down() {
    for managed in [true, false] {
        let (_dir, service, home, direct, _, _) = with_a_task_from_t3(managed).await;
        let named = async |title: &str| task_with(&home, "title", title).await.unwrap();
        let mut fresh = named("Outside").await;
        fresh["threadMode"] = json!("fresh_session");
        t3_call(&home, "scheduledTasks.upsert", fresh).await;
        let before = named("Outside").await;
        assert_eq!(before["threadMode"], "fresh_session");
        let choice = model();
        let liquid = direct.clone().for_liquid();
        let update = liquid.agent_update("news-bot", None, None, Some(&choice), None, None);
        assert_eq!(update.await.is_ok(), managed);
        assert_eq!(named("Outside").await, before);

        for (mode, own) in [
            (Permissions::Supervised, "approval-required"),
            (Permissions::FullAccess, "full-access"),
        ] {
            let update =
                direct.agent_update("news-bot", None, None, Some(&choice), Some(mode), None);
            update.await.unwrap();
            let outside = named("Outside").await;
            assert_eq!(outside["createdAt"], before["createdAt"]);
            assert_eq!(outside["modelSelection"], before["modelSelection"]);
            assert_eq!(outside["threadMode"], "fresh_session");
            assert_eq!(outside["threadId"], before["threadId"]);
            assert_eq!(outside["runtimeMode"], "approval-required");
            let runner = named("runner").await;
            assert_eq!(runner["runtimeMode"], own);
        }
        let baseline = agents::baseline_tasks(&home);
        let seen = baseline.iter().find(|task| task["title"] == "Outside");
        let seen = seen.unwrap();
        assert_eq!(seen["modelSelection"], before["modelSelection"]);
        assert_eq!(seen["runtimeMode"], "approval-required");
        assert!(direct.agent_changes("news-bot").await.unwrap().is_empty());
        service.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restart_does_not_turn_a_routines_change_into_a_persons() {
    let (_dir, service, home, direct, project, agent) = with_a_task_from_t3(true).await;
    let thread = project.open(&agent.thread).await.unwrap();
    let original = direct.agent_instructions("news-bot").await.unwrap();
    let store = handoff::store(&home, ".");
    handoff::refuse_changes(&store);
    run_live(&thread, "runner").await.unwrap();
    wait(&thread, completed(2)).await;
    tell(&thread, "hello").await;
    wait(&thread, completed(3)).await;
    service.stop().await;
    store.execute_batch("DROP TRIGGER refuse_change").unwrap();
    let (_service, direct) = start_service(&home).await;
    let change = settle("the change is recorded", async || {
        let changes = direct.agent_changes("news-bot").await.unwrap();
        changes.into_iter().next()
    })
    .await;
    assert!(change.held);
    settle("the change is taken back", async || {
        let now = direct.agent_instructions("news-bot").await.unwrap();
        (now == original).then_some(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_that_a_restart_cuts_off_is_reviewed_although_a_message_waits() {
    let (_dir, service, home, direct, project, agent) = with_a_task_from_t3(true).await;
    let thread = project.open(&agent.thread).await.unwrap();
    let original = direct.agent_instructions("news-bot").await.unwrap();
    let written = direct.agents().await.unwrap()[0]
        .memory
        .join("instructions.md");
    run_live(&thread, "runner").await.unwrap();
    let waiting = thread.send_with("hello", false, Default::default());
    waiting.await.unwrap();
    let end = tokio::time::Instant::now() + Duration::from_secs(60);
    while std::fs::read_to_string(&written).is_ok_and(|now| now == original) {
        assert!(tokio::time::Instant::now() < end, "the run changed nothing");
        tokio::time::sleep(Duration::from_micros(200)).await;
    }
    service.stop().await;
    let (_service, direct) = start_service(&home).await;
    settle("the change is held and taken back", async || {
        let changes = direct.agent_changes("news-bot").await.unwrap();
        let now = direct.agent_instructions("news-bot").await.unwrap();
        (changes.iter().any(|change| change.held) && now == original).then_some(())
    })
    .await;
    let changes = direct.agent_changes("news-bot").await.unwrap();
    assert!(changes.iter().all(|change| change.held), "{changes:?}");
}

async fn with_an_unrecorded_return() -> (tempdir::Dir, Service, PathBuf, Agent, &'static str) {
    let (dir, service, home, direct, project, agent) = with_a_task_from_t3(true).await;
    let thread = project.open(&agent.thread).await.unwrap();
    let liquid = direct.clone().for_liquid();
    routine_added(&liquid, "remover", "remover", "instruct-and-remove-task").await;
    let cut = "UPDATE OF seen_routines ON agent_profile";
    handoff::refuse(&handoff::store(&home, "."), cut, "cut");
    let removed = task_with(&home, "title", "Outside").await.unwrap();
    run_live(&thread, "remover").await.unwrap();
    wait(&thread, completed(2)).await;
    settle("T3 has the routine again", async || {
        let again = task_with(&home, "title", "Outside").await?;
        (again["createdAt"] != removed["createdAt"]).then_some(())
    })
    .await;
    (dir, service, home, agent, cut)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_returned_routine_a_person_edited_does_not_hold_edits_of_the_others() {
    others_stay_a_persons(false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_foreign_task_holds_no_edits_of_the_others_and_an_expired_routine_stays_gone() {
    others_stay_a_persons(true).await;
}

async fn others_stay_a_persons(foreign: bool) {
    let (_dir, service, home, agent, cut) = with_an_unrecorded_return().await;
    service.stop().await;
    let store = handoff::store(&home, ".");
    let (service, direct) = start_service(&home).await;
    let mut outside = task_with(&home, "title", "Outside").await.unwrap();
    let id = json!({"id": outside["id"]});
    outside["prompt"] = json!("Written by somebody else.");
    if foreign {
        outside.as_object_mut().unwrap().remove("createdAt");
        t3_call(&home, "scheduledTasks.delete", id.clone()).await;
    }
    t3_call(&home, "scheduledTasks.upsert", outside).await;
    handoff::allow(&store, cut);
    let compared = async |turn: u64| {
        let expected = json!([agent.thread, turn]).to_string();
        settle("the run counts as compared", async || {
            let sql = "SELECT noticed FROM agent_profile";
            let noticed: Option<String> = store.query_row(sql, [], |row| row.get(0)).ok()?;
            (noticed? == expected).then_some(())
        })
        .await;
    };
    compared(2).await;

    let mut own = task_with(&home, "id", "own").await.unwrap();
    own["prompt"] = json!("append x");
    t3_call(&home, "scheduledTasks.upsert", own).await;
    settle("the edit is observed", async || {
        let seen = agents::baseline_tasks(&home);
        let edited = |task: &serde_json::Value| task["prompt"] == "append x";
        seen.iter().any(edited).then_some(())
    })
    .await;
    let project = direct.project(Path::new(&agent.root)).await.unwrap();
    let thread = project.open(&agent.thread).await.unwrap();
    run_live(&thread, "own").await.unwrap();
    wait(&thread, completed(3)).await;
    compared(3).await;
    let own = task_with(&home, "id", "own").await.unwrap();
    assert_eq!(own["prompt"], "append x");
    let outside = task_with(&home, "title", "Outside").await.unwrap();
    assert_eq!(outside["prompt"], "Written by somebody else.");
    assert_eq!(handoff::count(&store, "agent_unreverted"), 1);

    let (_service, direct) = if foreign {
        service.stop().await;
        let mut seen = agents::baseline_tasks(&home);
        let open = seen.iter_mut().find(|task| task["title"] == "Outside");
        open.unwrap()["schedule"] = json!({"type": "once", "runAt": "2025-01-01T00:00:00.000Z"});
        let sql = "UPDATE agent_profile SET seen_routines = ?1";
        store.execute(sql, [json!(seen).to_string()]).unwrap();
        start_service(&home).await
    } else {
        (service, direct)
    };
    t3_call(&home, "scheduledTasks.delete", id).await;
    settle("the take-back ends", async || {
        (handoff::count(&store, "agent_unreverted") == 0).then_some(())
    })
    .await;
    let back = task_with(&home, "title", "Outside").await;
    let back = back.map(|task| task["prompt"].clone());
    assert_eq!(back, (!foreign).then(|| json!("instruct")));
    let changes = direct.agent_changes("news-bot").await.unwrap();
    assert_eq!(changes.len(), 2, "{changes:?}");
    assert!(changes.iter().all(|change| change.held), "{changes:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_routine_t3_has_again_is_recorded_after_a_restart_and_a_persons_edit_then_stays() {
    let (_dir, service, home, agent, cut) = with_an_unrecorded_return().await;
    service.stop().await;
    let store = handoff::store(&home, ".");
    handoff::allow(&store, cut);
    let (service, direct_again) = start_service(&home).await;
    settle("the review ends", async || {
        let changes = direct_again.agent_changes("news-bot").await.ok()?;
        let open = handoff::count(&store, "agent_unreverted");
        (open == 0 && changes.iter().filter(|change| change.held).count() == 2).then_some(())
    })
    .await;

    let project = direct_again.project(Path::new(&agent.root)).await.unwrap();
    let thread = project.open(&agent.thread).await.unwrap();
    tell(&thread, "wait").await;
    until_running(&thread).await;
    let waiting = thread.send_with("hello", false, Default::default());
    waiting.await.unwrap();
    service.stop().await;
    let (service, _direct) = start_service(&home).await;
    let mut edited = task_with(&home, "title", "Outside").await.unwrap();
    edited["prompt"] = json!("Written by a person.");
    t3_call(&home, "scheduledTasks.upsert", edited).await;
    service.stop().await;
    let (_service, direct) = start_service(&home).await;
    let told = settle("the edit is told", async || {
        let changes = direct.agent_changes("news-bot").await.ok()?;
        let changed = |change: &AgentChange| change.kind == AgentChangeKind::RoutineChanged;
        changes.into_iter().find(changed)
    })
    .await;
    assert!(!told.held, "{told:?}");
    let kept = task_with(&home, "title", "Outside").await.unwrap();
    assert_eq!(kept["prompt"], "Written by a person.");
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_an_agent_in_liquid_leaves_the_routines_outside_liquid_running() {
    for managed in [true, false] {
        let case = Case::run(managed, false).await;
        case.addition().await;
        routine_added(&case.liquid, "own", "Own", "Read.").await;
        let project = case.direct.projects().await.unwrap().remove(0);
        let project = case.direct.project(Path::new(&project.root)).await.unwrap();
        let agent = case.direct.agents().await.unwrap().remove(0);
        let thread = project.open(&agent.thread).await.unwrap();
        let outside = async || {
            let mut tasks = t3_tasks(&case.home).await;
            tasks.retain(|task| task["id"] != "own" && (!managed || task["id"] != FEEDS));
            tasks
        };
        let before = outside().await;
        assert_eq!(before.len(), if managed { 1 } else { 2 });

        case.liquid.agent_remove("news-bot").await.unwrap();
        assert!(case.direct.agents().await.unwrap().is_empty());
        assert_eq!(t3_tasks(&case.home).await, before);
        case.liquid_tasks(&[]).await;
        let direct = before.iter().find(|task| task["title"] == DIRECT).unwrap();
        assert_eq!(direct["enabled"], true);
        let id = direct["id"].as_str().unwrap();
        run_live(&thread, id).await.unwrap();
        wait(&thread, completed(3)).await;
        case.liquid_tasks(&[]).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_held_routine_from_t3_is_not_made_in_a_fresh_thread() {
    for managed in [true, false] {
        let case = Case::run(managed, true).await;
        let addition = case.addition().await;
        assert!(addition.held);
        settle("the held routine is taken back", async || {
            case.task("title", DIRECT).await.is_none().then_some(())
        })
        .await;
        let agent = case.direct.agents().await.unwrap().remove(0);
        let project = case.direct.project(Path::new(&agent.root)).await.unwrap();
        let first = project.open(&agent.thread).await.unwrap();
        tell(&first, "fill").await;
        deleted::replaced(&case.direct, &agent).await;

        let applied = case.direct.agent_apply("news-bot", addition.id).await;
        assert!(case.task("title", DIRECT).await.is_none());
        assert!(applied.is_err());
        let unapplicable = AgentChange {
            applies: false,
            ..addition.clone()
        };
        assert_eq!(case.addition().await, unapplicable);
        case.liquid
            .agent_undo("news-bot", addition.id)
            .await
            .unwrap();
        assert!(case.addition().await.undone);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_removed_task_from_t3_is_not_made_again_in_a_fresh_thread() {
    for managed in [true, false] {
        let (_dir, _service, home, direct, project, agent) = with_a_task_from_t3(managed).await;
        let first = project.open(&agent.thread).await.unwrap();
        tell(&first, "instruct-and-remove-task").await;
        let removal = settle("the removal is recorded", async || {
            let changes = direct.agent_changes("news-bot").await.unwrap();
            let mut changes = changes.into_iter();
            changes.find(|change| change.kind == AgentChangeKind::RoutineRemoved)
        })
        .await;
        assert!(!removal.held);
        tell(&first, "fill").await;
        let second = deleted::replaced(&direct, &agent).await;

        let undone = direct.agent_undo("news-bot", removal.id).await;
        assert_eq!(on_thread(&home, &second.thread).await, ["own", "runner"]);
        assert_eq!(t3_tasks(&home).await.len(), 2);
        assert!(undone.is_err());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rollback_overtaken_by_a_deletion_makes_no_task_from_t3_in_the_fresh_thread() {
    for managed in [true, false] {
        let (_dir, _service, home, direct, project, agent) = with_a_task_from_t3(managed).await;
        let first = project.open(&agent.thread).await.unwrap();
        let owner = if managed {
            direct.clone().for_liquid()
        } else {
            direct.clone()
        };
        routine_added(&owner, "remover", "remover", "instruct-and-remove-task").await;
        run_live(&first, "remover").await.unwrap();
        wait(&first, |seen| {
            seen.transcript.iter().any(|item| item.text == "Removed.")
        })
        .await;
        let store = handoff::store(&home, ".");
        store.execute_batch("BEGIN IMMEDIATE").unwrap();
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let deletion = json!({
            "type": "thread.delete", "commandId": "delete-overtaking", "threadId": agent.thread
        });
        t3_call(&home, "orchestration.dispatchCommand", deletion).await;
        store.execute_batch("COMMIT").unwrap();

        let next = deleted::replaced(&direct, &agent).await;
        let held = settle("the removal is held", async || {
            let changes = direct.agent_changes("news-bot").await.unwrap();
            changes
                .into_iter()
                .find(|change| change.held && change.kind == AgentChangeKind::RoutineRemoved)
        })
        .await;
        assert_eq!(
            held.thread, agent.thread,
            "the deletion overtook the rollback"
        );
        assert_eq!(
            on_thread(&home, &next.thread).await,
            ["own", "remover", "runner"]
        );
        assert_eq!(t3_tasks(&home).await.len(), 3);
        opened_with_approved_instructions(&direct, &project, &next).await;
    }
}

async fn opened_with_approved_instructions(
    direct: &remote::Host,
    project: &remote::Project,
    next: &Agent,
) {
    let opened = project.open(&next.thread).await.unwrap();
    let seen = wait(&opened, completed(1)).await;
    let opening = &seen.turns[0].prompt;
    assert!(opening.contains("Keep the news page current."), "{opening}");
    assert!(!opening.contains("Read the feeds."), "{opening}");
    let now = direct.agent_instructions("news-bot").await.unwrap();
    assert!(now.contains("Keep the news page current."), "{now}");
    let changes = direct.agent_changes("news-bot").await.unwrap();
    let mut texts = changes
        .iter()
        .filter(|change| change.kind == AgentChangeKind::Instructions);
    assert!(texts.next().unwrap().held);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_nobody_reviewed_before_its_thread_was_deleted_is_not_approved_by_a_restart() {
    for managed in [true, false] {
        let (_dir, service, home, direct, project, agent) = with_a_task_from_t3(managed).await;
        let first = project.open(&agent.thread).await.unwrap();
        let store = handoff::store(&home, ".");
        handoff::refuse_changes(&store);
        run_live(&first, "runner").await.unwrap();
        wait(&first, completed(2)).await;
        deleted::delete(&project, &agent.thread).await;
        service.stop().await;
        store
            .execute_batch("DROP TRIGGER refuse_change; DELETE FROM agent_unreverted")
            .unwrap();
        let (_service, direct_again) = start_service(&home).await;
        drop(direct);
        let next = deleted::replaced(&direct_again, &agent).await;
        let project = direct_again.project(Path::new(&agent.root)).await.unwrap();
        opened_with_approved_instructions(&direct_again, &project, &next).await;
    }
}

struct Refused {
    service: Service,
    home: PathBuf,
    direct: remote::Host,
    project: remote::Project,
    agent: Agent,
    thread: remote::Thread,
    store: rusqlite::Connection,
    _dir: tempdir::Dir,
}

async fn with_a_refused_review(managed: bool) -> Refused {
    let (_dir, repo, home) = fixture();
    let (service, direct) = start_service(&home).await;
    let liquid = direct.clone().for_liquid();
    let owner = if managed { &liquid } else { &direct };
    owner.agent_create(news_bot(&repo)).await.unwrap();
    let agent = owner.agents().await.unwrap().remove(0);
    let project = direct.project(&repo).await.unwrap();
    let thread = project.open(&agent.thread).await.unwrap();
    wait(&thread, completed(1)).await;
    for (id, title, prompt) in [
        (FEEDS, "Feeds", "Read."),
        ("runner", "Runner", "rewrite-and-add-task"),
    ] {
        routine_added(owner, id, title, prompt).await;
    }
    let store = handoff::store(&home, ".");
    handoff::refuse_changes(&store);
    run_live(&thread, "runner").await.unwrap();
    wait(&thread, completed(2)).await;
    let refused = Refused {
        service,
        home,
        direct,
        project,
        agent,
        thread,
        store,
        _dir,
    };
    refused.pending("Direct").await;
    refused
}

impl Refused {
    async fn pending(&self, text: &str) {
        settle("the refused review is kept", async || {
            let sql = "SELECT changes FROM agent_unreverted";
            let kept: String = self.store.query_row(sql, [], |row| row.get(0)).ok()?;
            kept.contains(text).then_some(())
        })
        .await;
    }

    async fn feeds(&self) -> serde_json::Value {
        task_with(&self.home, "title", "Feeds").await.unwrap()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn what_an_operator_restricted_survives_a_refused_rollback_a_deletion_and_a_restart() {
    for (managed, restarts) in [(true, true), (false, true), (true, false), (false, false)] {
        let refused = with_a_refused_review(managed).await;
        let mut feeds = refused.feeds().await;
        feeds["gateScript"] = json!("exit 7");
        feeds["enabled"] = json!(false);
        feeds["runtimeMode"] = json!("approval-required");
        t3_call(&refused.home, "scheduledTasks.upsert", feeds).await;
        refused.pending("exit 7").await;
        deleted::delete(&refused.project, &refused.agent.thread).await;
        let drop_trigger = "DROP TRIGGER refuse_change";
        let mut host = refused.direct.clone();
        let _restarted;
        if restarts {
            refused.service.stop().await;
            refused.store.execute_batch(drop_trigger).unwrap();
            let (service, again) = start_service(&refused.home).await;
            (_restarted, host) = (service, again);
        } else {
            refused.store.execute_batch(drop_trigger).unwrap();
        }
        let next = deleted::replaced(&host, &refused.agent).await;
        let tasks = t3_tasks(&refused.home).await;
        let feeds = tasks.iter().find(|task| task["title"] == "Feeds").unwrap();
        assert_eq!(feeds["threadId"], next.thread);
        assert_eq!(feeds["prompt"], "Read.");
        assert_eq!(feeds["gateScript"], "exit 7");
        assert_eq!(feeds["enabled"], false);
        assert_eq!(feeds["runtimeMode"], "approval-required");
        assert!(tasks.iter().all(|task| task["title"] != DIRECT));
        let changes = host.agent_changes("news-bot").await.unwrap();
        let held = changes.iter().filter(|change| change.held);
        assert_eq!(held.count(), 2);
        let mut told = changes.iter().filter(|change| !change.held);
        let paused = told.next().map(|change| {
            let runner = change.routine.as_ref().unwrap();
            (&*runner.title, runner.enabled)
        });
        assert_eq!(paused, restarts.then_some(("Runner", false)));
        assert!(told.next().is_none());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_persons_edit_and_turn_neither_end_a_refused_rollback_nor_are_lost_by_it() {
    for managed in [true, false] {
        let refused = with_a_refused_review(managed).await;
        let thread = &refused.thread;
        let made = refused.feeds().await["createdAt"].clone();
        let made = made.as_str().unwrap();
        let delivery = thread.set_automation_delivery(FEEDS, made, Delivery::SteerOrStart);
        delivery.await.unwrap();
        let steering = refused.feeds().await["sendMode"].clone();
        let mut feeds = refused.feeds().await;
        feeds["title"] = json!("Feeds");
        feeds["schedule"]["everyMs"] = json!(7_200_000);
        t3_call(&refused.home, "scheduledTasks.upsert", feeds).await;
        if managed {
            refused.pending("7200000").await;
        }
        tell(thread, "hello").await;
        wait(thread, completed(3)).await;
        let drop_trigger = "DROP TRIGGER refuse_change";
        refused.store.execute_batch(drop_trigger).unwrap();
        settle("the agent's prompt is taken back", async || {
            (refused.feeds().await["prompt"] == "Read.").then_some(())
        })
        .await;
        let feeds = refused.feeds().await;
        assert_eq!(feeds["sendMode"], steering);
        assert_eq!(feeds["schedule"]["everyMs"], 7_200_000);
        settle("the added task is taken back", async || {
            let tasks = t3_tasks(&refused.home).await;
            tasks
                .iter()
                .all(|task| task["title"] != DIRECT)
                .then_some(())
        })
        .await;
        let changed = settle("both kinds of change are told", async || {
            let changes = refused.direct.agent_changes("news-bot").await.unwrap();
            let changed = |change: &AgentChange| change.kind == AgentChangeKind::RoutineChanged;
            let changed: Vec<_> = changes.into_iter().filter(changed).collect();
            (changed.len() == 2).then_some(changed)
        })
        .await;
        let held = changed.iter().find(|change| change.held).unwrap();
        assert_eq!(held.turn, Some(2));
        refused
            .direct
            .agent_apply("news-bot", held.id)
            .await
            .unwrap();
        let feeds = refused.feeds().await;
        assert_eq!(feeds["prompt"], "Read everything.");
        assert_eq!(feeds["sendMode"], steering);
        assert_eq!(feeds["schedule"]["everyMs"], 7_200_000);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_that_was_never_compared_is_held_although_a_person_wrote_since() {
    for pending in [true, false] {
        let refused = with_a_refused_review(true).await;
        let original = refused.direct.agent_instructions("news-bot").await;
        let original = original.unwrap();
        let mut later = refused.feeds().await;
        later["id"] = json!("later");
        later["title"] = json!("Later");
        later["prompt"] = json!("instruct");
        let drop_trigger = "DROP TRIGGER refuse_change";
        if !pending {
            refused.store.execute_batch(drop_trigger).unwrap();
            settle("the first run is taken back", async || {
                let sql = "SELECT COUNT(*) FROM agent_unreverted";
                let left: i64 = refused.store.query_row(sql, [], |row| row.get(0)).ok()?;
                (left == 0).then_some(())
            })
            .await;
        }
        t3_call(&refused.home, "scheduledTasks.upsert", later).await;
        refused.store.execute_batch("BEGIN IMMEDIATE").unwrap();
        t3_call(
            &refused.home,
            "scheduledTasks.runNow",
            json!({"id": "later"}),
        )
        .await;
        wait(&refused.thread, completed(3)).await;
        tell(&refused.thread, "hello").await;
        wait(&refused.thread, completed(4)).await;
        if pending {
            refused.store.execute_batch(drop_trigger).unwrap();
        }
        refused.store.execute_batch("COMMIT").unwrap();
        let changes = settle("the change is taken back", async || {
            let changes = refused.direct.agent_changes("news-bot").await.ok()?;
            let written = |change: &AgentChange| change.kind == AgentChangeKind::Instructions;
            let changes: Vec<_> = changes.into_iter().filter(written).collect();
            (!changes.is_empty()).then_some(changes)
        })
        .await;
        assert!(changes.iter().all(|change| change.held), "{pending}");
        settle("the instructions are the approved ones", async || {
            let now = refused.direct.agent_instructions("news-bot").await;
            (now.as_ref() == Ok(&original)).then_some(())
        })
        .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn held_reviews_of_a_deleted_thread_are_shown_in_the_next_and_stay_bound_to_their_own() {
    for managed in [true, false] {
        let refused = with_a_refused_review(managed).await;
        let direct = &refused.direct;
        let liquid = direct.clone().for_liquid();
        let origin = &refused.agent.thread;
        let drop_trigger = "DROP TRIGGER refuse_change";
        refused.store.execute_batch(drop_trigger).unwrap();
        settle("the run is taken back", async || {
            let changes = direct.agent_changes("news-bot").await.unwrap();
            let sql = "SELECT COUNT(*) FROM agent_unreverted";
            let pending: i64 = refused.store.query_row(sql, [], |row| row.get(0)).unwrap();
            (changes.len() == 2 && pending == 0).then_some(())
        })
        .await;
        let now = direct.agent_instructions("news-bot").await.unwrap();
        let proposed = format!("{now}\nBe brief.");
        let kind = AgentChangeKind::Instructions;
        let written = hold(&refused.home, kind, &now, Some(&proposed));
        let shown = async |host: &remote::Host| {
            let changes = host.agent_changes("news-bot").await.unwrap();
            assert_eq!(changes.len(), 3);
            for change in &changes {
                assert!(change.held && !change.undone);
                assert_eq!(change.thread, *origin);
            }
            let places: Vec<_> = changes
                .iter()
                .map(|change| change.shown_in.clone())
                .collect();
            assert!(places.iter().all(|place| *place == places[0]));
            let applicable = changes.into_iter().filter(|change| change.applies);
            (places[0].clone(), applicable.count())
        };
        assert_eq!(shown(direct).await, (origin.clone(), 3));
        assert_eq!(
            shown(&liquid).await,
            (origin.clone(), 1 + usize::from(managed))
        );

        deleted::delete(&refused.project, origin).await;
        let next = deleted::replaced(direct, &refused.agent).await.thread;
        assert_eq!(shown(direct).await, (next.clone(), 1));
        assert_eq!(shown(&liquid).await, (next.clone(), 1));
        let before = t3_tasks(&refused.home).await;
        for change in direct.agent_changes("news-bot").await.unwrap() {
            if change.id != written {
                assert!(!change.applies);
                assert!(direct.agent_apply("news-bot", change.id).await.is_err());
                assert!(liquid.agent_apply("news-bot", change.id).await.is_err());
            }
        }
        assert_eq!(t3_tasks(&refused.home).await, before);
        assert_eq!(shown(direct).await, (next.clone(), 1));

        let restricted = Some(Permissions::Supervised);
        let update = direct.agent_update("news-bot", None, None, None, restricted, None);
        update.await.unwrap();
        assert_eq!(shown(&liquid).await, (next.clone(), 0));
        assert_eq!(shown(direct).await, (next, 1));
        direct.agent_apply("news-bot", written).await.unwrap();
        let now = direct.agent_instructions("news-bot").await.unwrap();
        assert!(now.contains("Be brief."));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn how_a_held_review_was_closed_is_kept_with_it() {
    use meta_harness_core::AgentChangeOutcome::{Discarded, Dismissed};
    let (_dir, service, home, direct, _, _) = with_a_task_from_t3(true).await;
    let liquid = direct.clone().for_liquid();
    let before = t3_tasks(&home).await;
    let task = |title: &str| before.iter().find(|task| task["title"] == title).unwrap();
    let (outside, own) = (task("Outside").to_string(), task("own").to_string());
    let removed = |text: &str| hold(&home, AgentChangeKind::RoutineRemoved, text, None);
    let notice = removed(&outside);
    let mine = removed(&own);
    let written = hold(
        &home,
        AgentChangeKind::Instructions,
        "Before",
        Some("After"),
    );
    let by_operator = removed(&outside);
    let unrecorded = removed(&own);
    let edited = hold(&home, AgentChangeKind::Instructions, "Before", None);
    let store = handoff::store(&home, ".");
    let run = |sql: &str, id: i64| store.execute(sql, [id]).unwrap();
    run(
        "UPDATE agent_change SET undone = 1 WHERE id = ?1",
        unrecorded,
    );
    run("UPDATE agent_change SET held = 0 WHERE id = ?1", edited);

    let refuse = "CREATE TRIGGER refuse_outcome BEFORE UPDATE OF outcome ON agent_change
                  BEGIN SELECT RAISE(ABORT, 'refused'); END;";
    store.execute_batch(refuse).unwrap();
    assert!(liquid.agent_undo("news-bot", notice).await.is_err());
    let closed = async |host: &remote::Host| -> Vec<_> {
        let changes = host.agent_changes("news-bot").await.unwrap().into_iter();
        let closed = changes.filter(|change| change.undone);
        closed.map(|change| (change.id, change.outcome)).collect()
    };
    assert_eq!(closed(&direct).await, [(unrecorded, None)]);
    store.execute_batch("DROP TRIGGER refuse_outcome").unwrap();

    for id in [notice, mine, written] {
        liquid.agent_undo("news-bot", id).await.unwrap();
    }
    for id in [by_operator, edited] {
        direct.agent_undo("news-bot", id).await.unwrap();
    }
    let expected = [
        (notice, Some(Dismissed)),
        (mine, Some(Discarded)),
        (written, Some(Discarded)),
        (by_operator, Some(Discarded)),
        (unrecorded, None),
        (edited, None),
    ];
    assert_eq!(closed(&liquid).await, expected);
    service.stop().await;
    let created = task("Outside")["createdAt"].as_str().unwrap();
    let id = task("Outside")["id"].as_str().unwrap();
    let owned = "INSERT OR REPLACE INTO routine (id, created, origin, manager, state)
                 VALUES (?1, ?2, 'made', 'liquid', 'here')";
    store.execute(owned, [id, created]).unwrap();
    let (_service, direct) = start_service(&home).await;
    assert_eq!(closed(&direct).await, expected);
    let liquid = direct.for_liquid();
    let shown = liquid.agent_changes("news-bot").await.unwrap().remove(0);
    assert!(!shown.outside_liquid && shown.routine.is_some());
    assert_eq!(shown.outcome, Some(Dismissed));
    assert_eq!(t3_tasks(&home).await, before);
}

#[tokio::test(flavor = "multi_thread")]
async fn liquid_only_pauses_and_deletes_a_restricted_routine_of_a_full_access_agent() {
    use meta_harness_core::{TaskChange, TaskEdit};
    let (_dir, _service, home, direct, project, agent) = with_a_task_from_t3(true).await;
    let liquid = direct.clone().for_liquid();
    let own = async || task_with(&home, "id", "own").await;
    let mut restricted = own().await.unwrap();
    restricted["runtimeMode"] = json!("approval-required");
    restricted["enabled"] = json!(false);
    t3_call(&home, "scheduledTasks.upsert", restricted).await;
    let before = own().await.unwrap();
    let agents = liquid.agents().await.unwrap();
    assert_eq!(agents[0].permissions, Permissions::FullAccess);
    let listed = liquid
        .watch_scheduled_tasks()
        .await
        .unwrap()
        .current()
        .tasks;
    let mode = |id: &str| {
        let task = listed.iter().find(|task| task.automation.id == id).unwrap();
        assert_eq!(task.thread.as_ref(), Some(&agent.thread));
        task.setup.as_ref().unwrap().permissions
    };
    assert_eq!(mode("own"), Permissions::Supervised);
    assert_eq!(mode("runner"), Permissions::FullAccess);

    let created_at = before["createdAt"].as_str().unwrap().to_owned();
    let edit = TaskEdit {
        prompt: Some("Blocked".into()),
        ..Default::default()
    };
    for change in [
        TaskChange::RunNow,
        TaskChange::Enabled(true),
        TaskChange::Edit(Box::new(edit)),
        TaskChange::Delivery(Delivery::SteerOrStart),
    ] {
        let refused = liquid.change_task("own", &created_at, change).await;
        assert_refused(refused, "Full Access");
    }
    drop(project);
    let project = liquid.project(Path::new(&agent.root)).await.unwrap();
    let thread = project.open(&agent.thread).await.unwrap();
    let run = thread.run_automation_now("own", &created_at).await;
    assert_refused(run, "Full Access");
    let enable = thread
        .set_automation_enabled("own", &created_at, true)
        .await;
    assert_refused(enable, "Full Access");
    let delivery = Delivery::SteerOrStart;
    let delivery = thread
        .set_automation_delivery("own", &created_at, delivery)
        .await;
    assert_refused(delivery, "Full Access");
    assert_eq!(own().await.unwrap(), before);

    thread
        .set_automation_enabled("own", &created_at, false)
        .await
        .unwrap();
    let pause = TaskChange::Enabled(false);
    liquid.change_task("own", &created_at, pause).await.unwrap();
    assert_eq!(own().await.unwrap()["enabled"], false);
    liquid
        .agent_routine_remove("news-bot", "own", &created_at)
        .await
        .unwrap();
    assert!(own().await.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn liquid_rewrites_an_existing_routine_only_with_full_access() {
    use AgentChangeKind::{RoutineAdded, RoutineChanged, RoutineRemoved};
    use agents::record_routine;
    let (_dir, _service, home, direct, _, _) = with_a_task_from_t3(true).await;
    let liquid = direct.clone().for_liquid();
    let live = async |id: &str| task_with(&home, "id", id).await;
    let applies = async |host: &remote::Host, id: i64| {
        let changes = host.agent_changes("news-bot").await.unwrap();
        changes
            .iter()
            .find(|change| change.id == id)
            .unwrap()
            .applies
    };
    let mut own = live("own").await.unwrap();
    own["runtimeMode"] = json!("approval-required");
    own["enabled"] = json!(false);
    t3_call(&home, "scheduledTasks.upsert", own).await;
    settle("the restriction is observed", async || {
        let mut seen = agents::baseline_tasks(&home).into_iter();
        let own = seen.find(|task| task["id"] == "own")?;
        (own["runtimeMode"] == "approval-required").then_some(())
    })
    .await;

    for (id, full) in [("own", false), ("runner", true)] {
        let now = live(id).await.unwrap();
        let mut other = now.clone();
        other["prompt"] = json!("Other.");
        other["enabled"] = json!(true);
        let held = record_routine(&home, RoutineChanged, true, Some(&now), Some(&other));
        let past = record_routine(&home, RoutineChanged, false, Some(&other), Some(&now));
        assert!(applies(&direct, held).await);
        assert_eq!(applies(&liquid, held).await, full);
        if full {
            liquid.agent_apply("news-bot", held).await.unwrap();
            assert_eq!(live(id).await.unwrap()["prompt"], "Other.");
            liquid.agent_undo("news-bot", held).await.unwrap();
            assert_eq!(live(id).await.unwrap()["prompt"], now["prompt"]);
            liquid.agent_undo("news-bot", past).await.unwrap();
            let undone = live(id).await.unwrap();
            assert_eq!(undone["prompt"], "Other.");
            assert_eq!(undone["runtimeMode"], "full-access");
            continue;
        }
        assert_refused(liquid.agent_apply("news-bot", held).await, "Full Access");
        assert_refused(liquid.agent_undo("news-bot", past).await, "Full Access");
        liquid.agent_undo("news-bot", held).await.unwrap();
        assert_eq!(live(id).await.unwrap(), now);
        direct.agent_undo("news-bot", past).await.unwrap();
        let undone = live(id).await.unwrap();
        assert_eq!(undone["prompt"], "Other.");
        assert_eq!(undone["runtimeMode"], "approval-required");
    }

    let own = live("own").await.unwrap();
    let removal = record_routine(&home, RoutineRemoved, true, Some(&own), None);
    assert!(applies(&liquid, removal).await);
    liquid.agent_apply("news-bot", removal).await.unwrap();
    assert!(live("own").await.is_none());
    liquid.agent_undo("news-bot", removal).await.unwrap();
    let restored = live("own").await.unwrap();
    assert_eq!(restored["prompt"], own["prompt"]);
    assert_eq!(restored["runtimeMode"], "approval-required");

    let mut proposed = own;
    proposed["id"] = json!("proposed");
    let created = proposed["createdAt"].as_str().unwrap();
    let store = handoff::store(&home, ".");
    let own_it = "INSERT OR REPLACE INTO routine (id, created, origin, manager, state)
                  VALUES ('proposed', ?1, 'made', 'liquid', 'here')";
    store.execute(own_it, [created]).unwrap();
    let addition = record_routine(&home, RoutineAdded, true, None, Some(&proposed));
    assert!(applies(&liquid, addition).await);
    liquid.agent_apply("news-bot", addition).await.unwrap();
    let added = live("proposed").await.unwrap();
    assert_eq!(added["runtimeMode"], "approval-required");
    assert_eq!(added["enabled"], true);
    let made = added["createdAt"].as_str().unwrap();
    let run = meta_harness_core::TaskChange::RunNow;
    let run = liquid.change_task("proposed", made, run).await;
    assert_refused(run, "Full Access");
    liquid.agent_undo("news-bot", addition).await.unwrap();
    assert!(live("proposed").await.is_none());
    let agent = liquid.agents().await.unwrap().remove(0);
    assert_eq!(agent.permissions, Permissions::FullAccess);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_open_task_list_follows_a_thread_switch_and_names_the_agent_while_it_is_incomplete() {
    let (_dir, _service, home, direct, project, agent) = with_a_task_from_t3(true).await;
    let liquid = direct.clone().for_liquid();
    let mut watch = liquid.watch_scheduled_tasks().await.unwrap();
    let places = |list: &meta_harness_core::ScheduledTasks| {
        let place = |task: &meta_harness_core::ScheduledTask| {
            (task.automation.id.clone(), task.thread.clone().unwrap())
        };
        let mut places: Vec<_> = list.tasks.iter().map(place).collect();
        places.sort();
        places
    };
    let on = |thread: &str| ["own", "runner"].map(|id| (id.to_owned(), thread.to_owned()));
    let old = on(&agent.thread);
    assert_eq!(places(&watch.current()), old);
    assert!(watch.current().may_miss.is_empty());
    let lists = std::sync::Mutex::new(Vec::new());
    let recording = async {
        while let Some(list) = watch.changed().await {
            lists.lock().unwrap().push(list);
        }
    };
    let whole = |list: &meta_harness_core::ScheduledTasks, thread: &str| {
        places(list) == on(thread) && list.may_miss.is_empty()
    };
    let switching = async {
        deleted::delete(&project, &agent.thread).await;
        let next = deleted::replaced(&direct, &agent).await.thread;
        settle("the list is whole again", async || {
            let lists = lists.lock().unwrap();
            lists.last().filter(|list| whole(list, &next)).map(drop)
        })
        .await;
        tokio::time::sleep(Duration::from_secs(3)).await;
        next
    };
    let next = tokio::select! {
        () = recording => panic!("the list stays open"),
        next = switching => next,
    };
    assert_ne!(next, agent.thread);
    assert_eq!(on_thread(&home, &next).await, ["own", "runner"]);
    let (lists, new) = (lists.into_inner().unwrap(), on(&next));
    let mut named = 0;
    for list in &lists {
        let shown = places(list);
        assert!(
            shown
                .iter()
                .all(|place| old.contains(place) || new.contains(place))
        );
        if shown.len() < 2 {
            let [missing] = list.may_miss.as_slice() else {
                panic!("an incomplete list names nobody: {lists:?}");
            };
            assert_eq!((&missing.agent, &missing.title), (&agent.id, &agent.title));
            named += 1;
        }
    }
    assert!(named > 0, "the switch is seen while it happens: {lists:?}");
    assert!(whole(lists.last().unwrap(), &next));
}

#[tokio::test(flavor = "multi_thread")]
async fn t3_tells_a_created_task_from_an_overwritten_one_by_its_times() {
    let (_dir, _service, home, ..) = with_a_task_from_t3(false).await;
    let mut request = t3_tasks(&home).await.remove(0);
    request["id"] = json!("stamped");
    let save = async |request: &serde_json::Value| {
        let saved = t3_call(&home, "scheduledTasks.upsert", request.clone()).await;
        saved["task"].clone()
    };
    let made = save(&request).await;
    assert_eq!(made["createdAt"], made["updatedAt"]);
    request["requireExisting"] = json!(true);
    tokio::time::sleep(Duration::from_millis(5)).await;
    let overwritten = save(&request).await;
    assert_eq!(overwritten["createdAt"], made["createdAt"]);
    assert_ne!(overwritten["updatedAt"], made["updatedAt"]);
    t3_call(&home, "scheduledTasks.delete", json!({"id": "stamped"})).await;
    request.as_object_mut().unwrap().remove("requireExisting");
    let again = save(&request).await;
    assert_ne!(again["createdAt"], made["createdAt"]);
    assert_eq!(again["createdAt"], again["updatedAt"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_task_that_took_the_id_of_a_new_one_meanwhile_is_not_counted_as_created() {
    let (_dir, _service, home, direct, _, agent) = with_a_task_from_t3(false).await;
    let liquid = direct.clone().for_liquid();
    let mut other = t3_tasks(&home).await.remove(0);
    other["title"] = json!("Other");
    let project = other["projectId"].as_str().unwrap().to_owned();
    let task = |id: &str| NewTask {
        id: Some(id.into()),
        setup: TaskSetup {
            permissions: Permissions::FullAccess,
            ..scheduled_tasks::webhook(project.clone()).setup
        },
        ..scheduled_tasks::webhook(String::new())
    };
    let mut created = Vec::new();
    for id in ["added", "added-own", "asked", "task", "task-own"] {
        other["id"] = json!(id);
        mutation::lose(id, Loss::CallAfter("scheduledTasks.upsert", other.clone()));
        let host = [&direct, &liquid][usize::from(id.ends_with("own"))];
        let routine = requested::requested(id);
        created.push(match id {
            "asked" => requested::asked(&liquid, &agent.thread, routine)
                .await
                .is_ok(),
            _ if id.starts_with("task") => host.add_task(task(id)).await.is_ok(),
            _ => host.agent_routine_add("news-bot", routine).await.is_ok(),
        });
        let claimed: i64 = handoff::store(&home, ".")
            .query_row(
                "SELECT count(*) FROM routine
                 WHERE id = ?1 AND state IN ('here', 'waits', 'former')",
                [id],
                |row| row.get(0),
            )
            .unwrap();
        created.push(claimed > 0);
    }
    assert_eq!(created, [false; 10]);
    let standing = liquid.agent_routine_standing("asked").await;
    assert_eq!(standing, Ok(RoutineStanding::Unproven));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_edit_of_a_task_made_by_an_agent_keeps_its_origin() {
    let (_dir, _service, home, direct, project, agent) = with_a_task_from_t3(false).await;
    let mut request = t3_tasks(&home).await.remove(0);
    request["id"] = json!("by-an-agent");
    request["creationSource"] = json!("mcp");
    let made = t3_call(&home, "scheduledTasks.upsert", request).await;
    let edit = TaskEdit {
        title: Some("Renamed".into()),
        ..Default::default()
    };
    let created = made["task"]["createdAt"].as_str().unwrap();
    let change = TaskChange::Edit(edit.into());
    direct
        .change_task("by-an-agent", created, change)
        .await
        .unwrap();
    let thread = project.open(&agent.thread).await.unwrap();
    let delivering = thread.set_automation_delivery("by-an-agent", created, Delivery::SteerOrStart);
    delivering.await.unwrap();
    let task = task_with(&home, "id", "by-an-agent").await.unwrap();
    assert_eq!(task["title"], "Renamed");
    assert_eq!(task["sendMode"], "auto");
    assert_eq!(task["createdAt"], created);
    assert_eq!(task["creationSource"], "mcp");
}

#[tokio::test(flavor = "multi_thread")]
async fn undoing_or_applying_an_edit_leaves_a_routine_its_destination() {
    use AgentChangeKind::RoutineChanged;
    let (_dir, _service, home, direct, ..) = with_a_task_from_t3(false).await;
    let live = async || task_with(&home, "id", "runner").await.unwrap();
    for mode in ["fresh_session", "continue"] {
        for held in [false, true] {
            let mut edited = live().await;
            edited["threadMode"] = json!(mode);
            t3_call(&home, "scheduledTasks.upsert", edited).await;
            let now = live().await;
            assert_eq!(now["threadMode"], mode);
            let mut other = now.clone();
            other["prompt"] = json!(format!("Other {mode} {held}"));
            let (before, after) = if held { (&now, &other) } else { (&other, &now) };
            let change =
                agents::record_routine(&home, RoutineChanged, held, Some(before), Some(after));
            if held {
                direct.agent_apply("news-bot", change).await.unwrap();
            } else {
                direct.agent_undo("news-bot", change).await.unwrap();
            }
            let saved = live().await;
            assert_eq!(saved["prompt"], other["prompt"]);
            for key in ["threadMode", "threadId", "createdAt", "creationSource"] {
                assert_eq!(saved[key], now[key], "{key}");
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_removed_routine_made_again_keeps_its_destination() {
    let (_dir, repo, home) = fixture();
    let (_service, direct) = start_service(&home).await;
    let liquid = direct.for_liquid();
    let thread = employed(&liquid, &repo).await.1;
    routine_added(&liquid, "own", "Outside", "Check.").await;
    let live = async || task_with(&home, "id", "own").await.unwrap();
    let mut edited = live().await;
    edited["threadMode"] = json!("fresh_session");
    t3_call(&home, "scheduledTasks.upsert", edited).await;
    settle("the edit is observed", async || {
        let mut seen = agents::baseline_tasks(&home).into_iter();
        seen.find(|task| task["threadMode"] == "fresh_session")
    })
    .await;
    let before = live().await;
    tell(&thread, "instruct-and-remove-task").await;
    let removal = settle("the removal is recorded", async || {
        let mut changes = liquid.agent_changes("news-bot").await.unwrap().into_iter();
        changes.find(|change| change.kind == AgentChangeKind::RoutineRemoved)
    })
    .await;
    liquid.agent_undo("news-bot", removal.id).await.unwrap();
    let after = live().await;
    assert_ne!(after["createdAt"], before["createdAt"]);
    for key in ["threadMode", "threadId", "prompt", "runtimeMode"] {
        assert_eq!(after[key], before[key], "{key}");
    }
    assert_eq!(liquid.agent_routines("news-bot").await.unwrap().len(), 1);
}
