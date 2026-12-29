use super::*;

async fn with_a_working_agent(home: &Path, repo: &Path) -> (Service, String) {
    let (service, host) = start_service(home).await;
    let project = host.project(repo).await.unwrap();
    let asked = start("detach", Workspace::Checkout, Permissions::FullAccess);
    wait(&project.start(asked).await.unwrap(), |s| {
        s.transcript
            .iter()
            .any(|item| item.kind == meta_harness_core::ItemKind::CommandExecution)
    })
    .await;
    assert!(running::now(home).len() > 1, "T3 and its agent run");
    (service, t3_pid(home))
}

pub(super) fn t3_pid(home: &Path) -> String {
    json_file(&home.join("t3/userdata/server-runtime.json"))["pid"].to_string()
}

pub(super) fn signal(how: &str, pid: &str) {
    let sent = Command::new("kill").args([how, pid]).status().unwrap();
    assert!(sent.success());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_killed_t3_leaves_no_agent_working() {
    let (_dir, repo, home) = fixture();
    let (_service, t3) = with_a_working_agent(&home, &repo).await;
    signal("-KILL", &t3);
    assert_eq!(running::left(&home), [""; 0]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_t3_leaves_no_agent_working() {
    let (_dir, repo, home) = fixture();
    let (service, _) = with_a_working_agent(&home, &repo).await;
    service.stop().await;
    assert_eq!(running::now(&home), [""; 0]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_t3_that_does_not_answer_the_stop_leaves_no_agent_working() {
    let (_dir, repo, home) = fixture();
    let (service, t3) = with_a_working_agent(&home, &repo).await;
    signal("-STOP", &t3);
    service.stop().await;
    assert_eq!(running::left(&home), [""; 0]);
}
