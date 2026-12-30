use super::*;
use meta_harness_core::{
    EarlierTurns, ItemKind, LinkedThreadFrame, LinkedThreadProblem, LinkedThreadView, Outgoing,
};

type Frames = remote::Stream<LinkedThreadFrame>;

async fn frame(frames: &mut Frames) -> LinkedThreadFrame {
    tokio::time::timeout(Duration::from_secs(60), frames.recv())
        .await
        .expect("the linked host is read")
        .unwrap()
        .expect("the subagent stays open")
}

async fn viewed(frames: &mut Frames) -> LinkedThreadView {
    loop {
        match frame(frames).await {
            LinkedThreadFrame::View(view) => return *view,
            LinkedThreadFrame::Failure(Some(failure)) => panic!("{failure:?}"),
            _ => {}
        }
    }
}

fn prompts(view: &LinkedThreadView) -> usize {
    let items = view.snapshot.transcript.iter();
    items
        .filter(|item| item.kind == ItemKind::UserMessage)
        .count()
}

async fn view_ended(thread: &remote::Thread, environment: &str, subagent: &str) {
    settle("the open view has ended", async || {
        let asked = thread.linked_thread_earlier(environment, subagent).await;
        asked
            .is_err_and(|error| error.contains("not open"))
            .then_some(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_subagent_on_a_linked_host_is_read_through_the_host_of_its_thread() {
    let dir = tempdir::Dir::new();
    let (repo_a, repo_b, link) = handoff::linked_repos(dir.path()).await;
    let (a, b) = (&link.a.1, &link.b.1);
    let there = b.project(&repo_b).await.unwrap();
    let studio = b.environment_id().await.unwrap();
    let asks = format!("delegate-to {studio}");
    let project = a.project(&repo_a).await.unwrap();
    let thread = project
        .start(start(&asks, Workspace::Checkout, Permissions::FullAccess))
        .await
        .unwrap();
    wait(&thread, completed(1)).await;
    let subagent = settle("the subagent is listed", async || {
        let listed = thread.lineage().await.unwrap().subagents;
        listed.into_iter().find_map(|row| row.place_thread)
    })
    .await;
    assert_refused(
        thread.linked_thread_earlier(&studio, &subagent).await,
        "not open",
    );

    let mut frames = thread
        .linked_thread(&studio, &subagent, None)
        .await
        .unwrap();
    let mut view = viewed(&mut frames).await;
    assert_eq!((prompts(&view), view.earlier), (1, EarlierTurns::None));
    let own = there.open(&subagent).await.unwrap();
    assert_eq!(view.title, own.title().await.unwrap());
    let command = settle("the command is read", async || {
        let mut late = thread
            .linked_thread(&studio, &subagent, None)
            .await
            .unwrap();
        view = viewed(&mut late).await;
        let mut items = view.snapshot.transcript.iter();
        items
            .find(|item| item.kind == ItemKind::CommandExecution)
            .map(|item| item.id)
    })
    .await;
    own.stop().await.unwrap();
    wait(&own, |s| s.turns[0].status == TurnStatus::Aborted).await;
    let output = settle("the output is stored", async || {
        let read = thread
            .linked_command_output(&studio, &subagent, command)
            .await
            .unwrap();
        (!read.running).then_some(read)
    })
    .await;
    assert!(output.text.contains("line"), "{output:?}");

    for turn in 2..=12 {
        own.send_with("stream 1", false, Outgoing::default())
            .await
            .unwrap();
        wait(&own, completed(turn - 1)).await;
    }
    let mut beside = thread
        .linked_thread(&studio, &subagent, None)
        .await
        .unwrap();
    let followed = viewed(&mut beside).await;
    assert_eq!(
        (prompts(&followed), followed.earlier),
        (12, EarlierTurns::None)
    );
    drop((frames, beside));
    view_ended(&thread, &studio, &subagent).await;
    let mut frames = thread
        .linked_thread(&studio, &subagent, None)
        .await
        .unwrap();
    let recent = viewed(&mut frames).await;
    assert_eq!((prompts(&recent), recent.earlier), (10, EarlierTurns::More));
    assert_eq!(recent.snapshot.turns.len(), 12);
    for _ in 0..4 {
        let other = start("stream 1", Workspace::Checkout, Permissions::FullAccess);
        project.start(other).await.unwrap();
    }
    thread
        .linked_thread_earlier(&studio, &subagent)
        .await
        .unwrap();
    let whole = viewed(&mut frames).await;
    assert_eq!((prompts(&whole), whole.earlier), (12, EarlierTurns::None));

    let linked = a.hosts().await.unwrap().hosts;
    a.host_remove(&linked[0].name).await.unwrap();
    drop(frames);
    view_ended(&thread, &studio, &subagent).await;
    let mut frames = thread
        .linked_thread(&studio, &subagent, None)
        .await
        .unwrap();
    let LinkedThreadFrame::Failure(Some(failure)) = frame(&mut frames).await else {
        panic!("a removed link is told")
    };
    assert_eq!(failure.problem, LinkedThreadProblem::UnknownLink);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_links_another_hosts_t3_through_t3s_peer_link_and_removing_it_unlinks_it() {
    let dir = tempdir::Dir::new();
    let (home_a, home_b) = (dir.path().join("a"), dir.path().join("b"));
    let ((_a, a), (_b, b)) = tokio::join!(start_service(&home_a), start_service(&home_b));
    let port_b = remote_on_free(&b).await;
    let address = format!("ws://127.0.0.1:{port_b}");

    let code = invite(&b, ClientKind::Host, Access::Auto).await;
    let (name, _) = a
        .host_add(&address, &code, Some(Access::Auto))
        .await
        .unwrap();
    assert_eq!(name, b.environment_name().await.unwrap().to_lowercase());
    let listed = settle("the linked host is reachable", async || {
        a.hosts()
            .await
            .ok()
            .filter(|listed| listed.hosts.first().is_some_and(|linked| linked.reachable))
    })
    .await;
    assert_eq!(listed.hosts.len(), 1);
    assert!(listed.hosts[0].reachable);
    assert_eq!(listed.hosts[0].access, Access::Auto);
    assert_eq!(
        listed.hosts[0].environment,
        b.environment_id().await.unwrap()
    );
    let linked = t3_environments(&home_a);
    assert_eq!(linked.len(), 1);
    assert_eq!(
        linked[0]["environmentId"].as_str(),
        Some(b.environment_id().await.unwrap().as_str())
    );

    let (_c, c) = start_service(&dir.path().join("c")).await;
    let address_c = format!("ws://127.0.0.1:{}", remote_on_free(&c).await);
    let code = invite(&c, ClientKind::Host, Access::Auto).await;
    assert_refused(
        a.host_add(&address_c, &code, Some(Access::Auto)).await,
        "is linked already",
    );
    assert_eq!(t3_environments(&home_a).len(), 1);
    let code = invite(&c, ClientKind::Host, Access::ReadOnly).await;
    let reader = remote::pair(&address_c, &code, "reader").await.unwrap();
    let reader = remote::Host::connect_to(&address_c, &reader.token, "reader")
        .await
        .unwrap();
    assert_refused(
        reader.adopt_agent("thread", &handoff::carried("")).await,
        "may not make that call",
    );
    let code = invite(&c, ClientKind::Host, Access::ReadOnly).await;
    assert_refused(
        b.host_add(&address_c, &code, Some(Access::Auto)).await,
        "invited this host at read-only",
    );
    assert!(b.hosts().await.unwrap().hosts.is_empty());

    let label = a.environment_name().await.unwrap();
    assert_eq!(label, c.environment_name().await.unwrap());
    let code = invite(&b, ClientKind::Host, Access::Auto).await;
    c.host_add(&address, &code, Some(Access::Auto))
        .await
        .unwrap();
    let sessions = || link_sessions(&home_b, [&label, &format!("{label} 2")]);
    assert_eq!(sessions(), [1, 1]);
    b.revoke_client(&listed.hosts[0].client).await.unwrap();
    assert_eq!(sessions(), [0, 1]);
    a.host_remove(&name).await.unwrap();
    assert!(a.hosts().await.unwrap().hosts.is_empty());
    assert!(t3_environments(&home_a).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_to_link_a_host_stays_open_after_a_link_until_a_person_answers_it() {
    let (dir, repo, _) = fixture();
    let (home_a, home_b) = (dir.path().join("a"), dir.path().join("b"));
    let ((_a, a), (_b, b)) = tokio::join!(start_service(&home_a), start_service(&home_b));
    let asks = format!("link {}", b.environment_id().await.unwrap());
    let project = a.project(&repo).await.unwrap();
    let thread = project
        .start(start(&asks, Workspace::Checkout, Permissions::FullAccess))
        .await
        .unwrap();
    let request = |snapshot: &Snapshot| {
        let mut items = snapshot.transcript.iter();
        items.find_map(|item| match &item.detail {
            ItemDetail::Event(event) if event.kind == ChatEventKind::LinkRequest => {
                Some((**event).clone())
            }
            _ => None,
        })
    };
    let asked = wait(&thread, |s| completed(1)(s) && request(s).is_some()).await;
    let asked = request(&asked).unwrap();
    assert_eq!(asked.to.as_deref(), Some("desk"));
    assert_eq!(asked.note.as_deref(), Some("To run the tests there"));
    let id = asked.link.clone().expect("the request can be answered");

    let address = format!("ws://127.0.0.1:{}", remote_on_free(&b).await);
    let code = invite(&b, ClientKind::Host, Access::Auto).await;
    a.host_add(&address, &code, Some(Access::Auto))
        .await
        .unwrap();
    assert_eq!(t3_environments(&home_a).len(), 1);
    assert_eq!(request(&thread.snapshot().await.unwrap()), Some(asked));

    thread.link_decline(&id).await.unwrap();
    let declined =
        |s: &Snapshot| request(s).is_some_and(|event| event.source.as_deref() == Some("declined"));
    let answered = request(&wait(&thread, declined).await).unwrap();
    assert_eq!(answered.link, None);
    assert_eq!(t3_environments(&home_a).len(), 1);
}

fn link_sessions<const N: usize>(home: &Path, labels: [&str; N]) -> [usize; N] {
    let list = t3_json(home, &["auth", "session", "list", "--json"]);
    labels.map(|label| {
        let label = format!("T3 Code · {label}");
        list.iter()
            .filter(|s| s["subject"] == "mcp-client" && s["client"]["label"] == label)
            .count()
    })
}

async fn receiving(dir: &Path) -> (Service, remote::Host, String) {
    let (service, b) = start_service(&dir.join("b")).await;
    let port = remote_on_free(&b).await;
    (service, b, format!("ws://127.0.0.1:{port}"))
}

async fn paired_host(b: &remote::Host, address: &str, client: &str) -> remote::Host {
    let code = invite(b, ClientKind::Host, Access::Auto).await;
    let paired = remote::pair(address, &code, client).await.unwrap();
    remote::Host::connect_to(address, &paired.token, client)
        .await
        .unwrap()
}

fn redeem(home: &Path, label: &str, url: &str, code: &str) -> std::process::Output {
    Command::new(t3())
        .args([
            "environment",
            "link",
            url,
            "--pairing-code",
            code,
            "--access",
            "auto",
        ])
        .env("T3CODE_HOME", home)
        .env("T3CODE_ENVIRONMENT_LABEL", label)
        .env("T3CODE_TELEMETRY_ENABLED", "false")
        .output()
        .unwrap()
}

fn redeem_as(home: &Path, label: &str, url: &str, code: &str) {
    let output = redeem(home, label, url, code);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn revoking_any_host_ends_a_session_under_a_label_no_paired_host_holds() {
    let dir = tempdir::Dir::new();
    let (service, b, address) = receiving(dir.path()).await;
    let alpha = paired_host(&b, &address, "alpha-host").await;
    let other = paired_host(&b, &address, "other-host").await;
    other.t3_pairing("Beta").await.unwrap();
    other.t3_pairing("Beta ").await.unwrap();
    assert_refused(other.t3_pairing("Desk").await, "\"Beta\"");
    let pairing = alpha.t3_pairing("Alpha").await.unwrap();
    redeem_as(
        &dir.path().join("decoy"),
        "Decoy",
        &pairing.url,
        &pairing.code,
    );
    let home_b = dir.path().join("b");
    assert_eq!(link_sessions(&home_b, ["Decoy"]), [1]);

    assert_refused(b.revoke_client("nobody").await, "no client named");
    assert_eq!(link_sessions(&home_b, ["Decoy"]), [1]);

    b.revoke_client("other-host").await.unwrap();

    assert_eq!(link_sessions(&home_b, ["Decoy"]), [0]);
    let alpha = paired_host(&b, &address, "laptop-host").await;
    let beta = paired_host(&b, &address, "beta-host").await;
    alpha.t3_pairing("Laptop").await.unwrap();
    let pairing = beta.t3_pairing("Laptop").await.unwrap();
    redeem_as(
        &dir.path().join("laptop"),
        "Laptop",
        &pairing.url,
        &pairing.code,
    );
    let home_b = dir.path().join("b");
    assert_eq!(link_sessions(&home_b, ["Laptop"]), [1]);

    service.stop().await;
    let updated = rusqlite::Connection::open(home_b.join("meta-harness.sqlite"))
        .unwrap()
        .execute(
            "UPDATE host_label SET migrated_from = 'Laptop'
             WHERE client = 'beta-host' AND label = 'Laptop 2'",
            [],
        )
        .unwrap();
    assert_eq!(updated, 1);
    let (_service, b) = start_service(&home_b).await;
    b.revoke_client("beta-host").await.unwrap();

    assert_eq!(link_sessions(&home_b, ["Laptop"]), [0]);
}
