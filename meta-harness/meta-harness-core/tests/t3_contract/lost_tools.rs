use super::*;

async fn within_the_next_tries(what: &str, mut done: impl AsyncFnMut() -> bool) {
    let began = std::time::Instant::now();
    let mut skipped = 0;
    while !done().await {
        let waited = began.elapsed();
        assert!(waited < Duration::from_secs(60), "{what}");
        if skipped < 5 && waited > Duration::from_secs(skipped + 1) {
            skipped += 1;
            tokio::time::pause();
            tokio::time::advance(Duration::from_secs(10)).await;
            tokio::time::resume();
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn a_stopped_thread_without_its_queue_has_only_its_new_tools() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let everyday = |servers| vec![set_of("everyday", servers)];
    let project = host.project(&repo).await.unwrap();
    for work in ["wait", "secret", "ask"] {
        apply_sets(&host, "w1", everyday(&["alpha", "beta"])).await;
        let begun = StartThread {
            set: SetChoice::Id("everyday".to_owned()),
            ..start("Go", Workspace::Checkout, Permissions::Supervised)
        };
        let thread = project.start(begun).await.unwrap();
        wait(&thread, completed(1)).await;
        tell(&thread, work).await;
        wait(&thread, |s| s.requests.is_empty() == (work == "wait")).await;
        until_running(&thread).await;
        tell(&thread, "offered").await;
        tell(&thread, "offered").await;
        let queued = |s: &Snapshot| {
            let queued = s.turns.iter().filter(|turn| turn.queued.is_some());
            queued.map(|turn| turn.number).collect::<Vec<_>>()
        };
        let messages = queued(&wait(&thread, |s| queued(s).len() == 2).await);

        apply_sets(&host, "w1", everyday(&["alpha"])).await;
        let lost = |s: &Snapshot| s.tools.as_ref().is_some_and(|tools| tools.reaches_lost);
        wait(&thread, |s| lost(s)).await;
        let listed = async || {
            let listed = host.threads().await.unwrap().into_iter();
            let mut listed = listed.filter(|listed| listed.thread.id == thread.id());
            listed.next().unwrap().thread.reaches_lost
        };
        settle("the thread is marked", async || {
            listed().await.then_some(())
        })
        .await;

        thread.stop().await.unwrap();
        let stopped = wait(&thread, |s| {
            s.requests.is_empty()
                && s.turns
                    .iter()
                    .all(|turn| turn.status != TurnStatus::Running)
        })
        .await;
        assert_eq!(queued(&stopped), messages, "{work}: nothing queued started");
        assert!(lost(&stopped), "{work}: a held queue keeps the tools");
        thread.stop().await.unwrap();
        assert_eq!(queued(&thread.snapshot().await.unwrap()), messages);
        for message in messages {
            thread.cancel_queued(message).await.unwrap();
        }
        within_the_next_tries(&format!("{work}: the tools arrive"), async || {
            let tools = thread.snapshot().await.unwrap().tools.unwrap();
            !tools.reaches_lost && !tools.pending
        })
        .await;
        let everyday = ThreadSet::Id("everyday".to_owned());
        on_set(&thread, everyday, &["alpha"]).await;
        settle("the mark goes", async || (!listed().await).then_some(())).await;
        let turns = thread.snapshot().await.unwrap().turns;
        assert!(
            turns
                .iter()
                .all(|turn| turn.prompt != "offered" || turn.status != TurnStatus::Completed)
        );
    }
    service.stop().await;
}
