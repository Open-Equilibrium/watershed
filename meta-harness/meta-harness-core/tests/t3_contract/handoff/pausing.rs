use super::*;
use deleted::{start_all, starting};

async fn paused_and_running(dir: &Path) -> (Hosts, remote::Thread, PathBuf) {
    let (link, thread) = departing_bot(dir).await;
    let a = &link.a.1;
    routine_added(&a.clone().for_liquid(), "Owned", "Owned", "Read.").await;
    for title in ["Direct", "Off"] {
        let routine = every_hour(title, "Read.");
        a.agent_routine_add("news-bot", routine).await.unwrap();
    }
    let home = dir.join("a");
    let off = in_t3(&home, "Off").await.unwrap();
    let identity = ["id", "createdAt"].map(|key| off[key].as_str().unwrap().to_owned());
    let set = thread.set_automation_enabled(&identity[0], &identity[1], false);
    set.await.unwrap();
    (link, thread, home)
}

async fn on(home: &Path) -> Vec<String> {
    let tasks = t3_tasks(home).await.into_iter();
    let on = tasks.filter(|task| task["enabled"] == true);
    let mut on: Vec<_> = on
        .map(|task| task["title"].as_str().unwrap().to_owned())
        .collect();
    on.sort();
    on
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_stays_when_its_routines_could_not_be_paused_first() {
    let dir = tempdir::Dir::new();
    let (link, thread, home) = paused_and_running(dir.path()).await;
    let t3 = rusqlite::Connection::open(home.join("t3/userdata/statev2.sqlite")).unwrap();
    t3.busy_timeout(Duration::from_secs(10)).unwrap();
    t3.execute_batch(
        "CREATE TRIGGER stay BEFORE UPDATE ON scheduled_tasks
         BEGIN SELECT RAISE(ABORT, 'stays'); END;",
    )
    .unwrap();
    let environment = link.b.1.environment_id().await.unwrap();
    let refused = thread.handoff_start(&environment, None, None).await;
    assert_refused(refused, "has not paused every routine");
    assert_eq!(thread.snapshot().await.unwrap().handoff, None);
    assert_eq!(on(&home).await, ["Direct", "Owned"]);
    assert!(starting(&link.a.1).await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_that_never_began_leaves_the_routines_paused_until_a_person_starts_them() {
    let dir = tempdir::Dir::new();
    let (link, thread, home) = paused_and_running(dir.path()).await;
    let a = &link.a.1;
    let environment = link.b.1.environment_id().await.unwrap();
    let mut told = a.agent_announcements().await.unwrap();
    let nowhere = thread
        .handoff_start(&environment, Some("no-project"), None)
        .await;
    assert!(nowhere.is_err(), "{nowhere:?}");
    announced(&mut told).await;
    assert!(on(&home).await.is_empty());
    let liquid = a.clone().for_liquid();
    assert_eq!(starting(a).await.len(), 2);
    assert_eq!(starting(&liquid).await.len(), 1, "only its own");
    link.a.0.stop().await;
    let (_service, a) = start_service(&home).await;
    assert!(on(&home).await.is_empty(), "nothing starts by itself");
    let liquid = a.clone().for_liquid();
    let all = starting(&a).await;
    let refused = liquid.agent_start_routines("news-bot", &all).await;
    assert!(refused.is_err(), "one of them is not Liquid's");
    start_all(&a).await.unwrap();
    assert_eq!(on(&home).await, ["Direct", "Owned"]);
    assert!(starting(&a).await.is_empty());
    assert!(a.agent_changes("news-bot").await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_routine_switched_on_in_t3_no_longer_counts_as_paused_by_the_move() {
    let dir = tempdir::Dir::new();
    let (link, thread, home) = paused_and_running(dir.path()).await;
    let a = &link.a.1;
    let environment = link.b.1.environment_id().await.unwrap();
    let nowhere = thread.handoff_start(&environment, Some("no-project"), None);
    assert!(nowhere.await.is_err());
    let task = in_t3(&home, "Direct").await.unwrap();
    let switch = async |on: bool| {
        let to = json!({"id": task["id"], "enabled": on});
        t3_call(&home, "scheduledTasks.setEnabled", to).await;
    };
    switch(true).await;
    settle("the choice made in T3 is noted", async || {
        let waits = "routine WHERE state = 'waits'";
        (count(&store(dir.path(), "a"), waits) == 1).then_some(())
    })
    .await;
    switch(false).await;
    let left = a.agent_arrived_routines("news-bot", false).await.unwrap();
    let left: Vec<_> = left.iter().map(|one| &*one.routine.title).collect();
    assert_eq!(left, ["Owned"]);
}
