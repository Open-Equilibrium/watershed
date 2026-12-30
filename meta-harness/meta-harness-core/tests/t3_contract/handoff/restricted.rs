use super::*;

async fn supervised(dir: &Path, thread: &remote::Thread) {
    let host = remote::Host::connect(&dir.join("a"), "operator")
        .await
        .unwrap();
    let project = host.project(&dir.join("repo-a")).await.unwrap();
    let direct = project.open(thread.id()).await.unwrap();
    let mode = Permissions::Supervised;
    direct.set_permissions(mode).await.unwrap();
    settle("the thread is restricted", async || {
        (thread.permissions().await == Ok(Some(mode))).then_some(())
    })
    .await;
}

async fn from_liquid(dir: &Path, link: &Hosts, thread: &remote::Thread) -> remote::Thread {
    let liquid = link.a.1.clone().for_liquid();
    let project = liquid.project(&dir.join("repo-a")).await.unwrap();
    project.open(thread.id()).await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restricted_thread_takes_its_agent_along_and_stays_restricted() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let [a, b] = [&link.a.1, &link.b.1];
    let routine = every_hour("Sent", "Read.");
    a.agent_routine_add("news-bot", routine).await.unwrap();
    let notes = |agent: &Agent| agent.memory.join("notes.md");
    let agent = a.agents().await.unwrap().remove(0);
    std::fs::write(notes(&agent), "Saw 4 items.\n").unwrap();
    supervised(dir.path(), &thread).await;
    let there = depart(&link, &thread).await;
    left(a).await;
    let arrived = b.agents().await.unwrap().remove(0);
    let told = std::fs::read_to_string(notes(&arrived)).unwrap();
    assert_eq!(told, "Saw 4 items.\n");
    assert_eq!(arrived.permissions, Permissions::Auto);
    assert_eq!(titles(b).await, ["Sent"]);
    let tasks = t3_tasks(&dir.path().join("b")).await;
    assert!(tasks.iter().all(|task| task["enabled"] == false));
    let there = opened(b, &dir.path().join("repo-b"), &there).await;
    assert_eq!(
        there.permissions().await.unwrap(),
        Some(Permissions::Supervised)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn liquid_moves_no_restricted_thread_and_leaves_its_routines_on() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let a = &link.a.1;
    let routine = every_hour("Sent", "Read.");
    a.agent_routine_add("news-bot", routine).await.unwrap();
    supervised(dir.path(), &thread).await;
    let mine = from_liquid(dir.path(), &link, &thread).await;
    let environment = link.b.1.environment_id().await.unwrap();
    let send = mine.send_with("append sent", false, Default::default());
    let unsent = send.await.unwrap_err();
    assert!(unsent.contains("Full Access"), "{unsent}");
    let unmoved = mine.handoff_start(&environment, None, None).await;
    assert_eq!(unmoved.unwrap_err(), unsent);
    assert_eq!(thread.snapshot().await.unwrap().handoff, None);
    let tasks = t3_tasks(&dir.path().join("a")).await;
    assert!(tasks.iter().all(|task| task["enabled"] == true));
    assert_eq!(a.agents().await.unwrap().len(), 1);
    assert!(link.b.1.agents().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_transfer_refused_before_it_was_recorded_blocks_no_later_try() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let a = &link.a.1;
    let routine = every_hour("Sent", "Read.");
    a.agent_routine_add("news-bot", routine).await.unwrap();
    let (here, there) = (store(dir.path(), "a"), store(dir.path(), "b"));
    there
        .execute_batch(
            "CREATE TRIGGER no_job BEFORE INSERT ON agent_transfer WHEN NEW.state='pending'
             BEGIN SELECT RAISE(ABORT, 'refused'); END;",
        )
        .unwrap();
    here.execute_batch(
        "CREATE TRIGGER cut BEFORE UPDATE OF sent ON agent_profile
         WHEN NEW.sent IS NULL AND OLD.sent IS NOT NULL
         BEGIN SELECT RAISE(ABORT, 'cut'); END;",
    )
    .unwrap();
    depart(&link, &thread).await;
    unfinished(a, thread.id()).await;
    there.execute_batch("DROP TRIGGER no_job").unwrap();
    here.execute_batch("DROP TRIGGER cut").unwrap();
    a.finish_move(thread.id()).await.unwrap();
    left(a).await;
    assert_eq!(link.b.1.agents().await.unwrap().len(), 1);
    assert_eq!(titles(&link.b.1).await, ["Sent"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_move_from_liquid_does_not_limit_the_next_move() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let a = &link.a.1;
    let routine = every_hour("Sent", "Read.");
    a.agent_routine_add("news-bot", routine).await.unwrap();
    let environment = link.b.1.environment_id().await.unwrap();
    let mine = from_liquid(dir.path(), &link, &thread).await;
    let nowhere = mine.handoff_start(&environment, Some("no-project"), None);
    nowhere.await.unwrap_err();
    assert_eq!(count(&store(dir.path(), "a"), "liquid_move"), 0);
    depart(&link, &thread).await;
    left(a).await;
    assert_eq!(titles(&link.b.1).await, ["Sent"]);
}
