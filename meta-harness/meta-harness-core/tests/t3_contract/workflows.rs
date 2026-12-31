use super::*;
use meta_harness_core::HostSettingsPatch;

#[tokio::test(flavor = "multi_thread")]
async fn a_workflow_goes_on_in_no_thread_that_may_still_reach_tools_it_lost() {
    let (dir, repo, _) = fixture();
    let (service, host) = start_service(dir.path()).await;
    let sets = |servers: &[&str]| vec![set_of("everyday", servers)];
    apply_sets(&host, "w1", sets(&["alpha", "beta"])).await;
    let project = host.project(&repo).await.unwrap();
    let begun = StartThread {
        set: SetChoice::Id("everyday".to_owned()),
        ..start("offered", Workspace::Checkout, Permissions::FullAccess)
    };
    let own = project.start(begun).await.unwrap();
    wait(&own, completed(1)).await;

    let on = HostSettingsPatch {
        workflows: Some(true),
        ..HostSettingsPatch::default()
    };
    host.update_host_settings(&on).await.unwrap();
    let source = r#"
const thread = { threadId: "THREAD" };
export default T3.workflow(
  "release",
  { version: 1, payload: T3.WebhookRequest, triggers: [T3.webhook("go")] },
  () => Effect.gen(function* () {
    yield* T3.agent("draft", { thread, brief: "Hi" });
    yield* T3.ask("ship", { title: "Ship it?", choices: ["yes"] });
    yield* T3.agent("announce", { thread, brief: "offered" });
  }),
);
"#;
    let source = source.replace("THREAD", own.id());
    let saved = host.save_workflow_definition("release.ts", &source).await;
    assert_eq!(saved.unwrap().problems, []);
    let (origin, _) = t3_session(dir.path());
    let database = dir.path().join("t3/userdata/statev2.sqlite");
    let t3 = rusqlite::Connection::open(database).unwrap();
    let hook: String = t3
        .query_row(
            "SELECT hook_id || '/' || token FROM workflow_hooks",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let address = format!("{origin}/api/hooks/{hook}");
    assert_eq!(scheduled_tasks::post(&address, "opened").await, 202);
    let asked = settle("the workflow asks", async || {
        let watch = host.watch_workflows().await.unwrap();
        watch.current().questions.pop()
    })
    .await;

    tell(&own, "secret").await;
    let shown = wait(&own, |s| s.requests.len() == 1).await;
    apply_sets(&host, "w1", sets(&["alpha"])).await;
    let answer = || host.answer_workflow(&asked.run_id, &asked.name, "yes", None);
    let early = answer().await.unwrap_err();
    assert!(early.contains("“draft”"), "{early}");
    assert_refused(Err::<(), _>(early), "may still reach tools");

    own.decline_secret(&shown.requests[0].id).await.unwrap();
    wait(&own, completed(3)).await;
    answer().await.unwrap();
    let ended = wait(&own, completed(4)).await;
    assert_eq!(ended.transcript.last().unwrap().text, "offered: alpha");
    service.stop().await;
}
