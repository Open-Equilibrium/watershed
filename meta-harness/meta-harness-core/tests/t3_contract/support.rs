use super::*;

pub(crate) async fn host(home: &Path) -> Host {
    without_own_providers(home);
    Host::start(HostConfig {
        binary: t3(),
        home: home.to_owned(),
        acp_agents: agents(home),
    })
    .await
    .expect("T3 starts")
}

pub(crate) async fn start_service(home: &Path) -> (Service, remote::Host) {
    start_with(service_config(home), home).await
}

pub(crate) async fn start_with(config: ServiceConfig, home: &Path) -> (Service, remote::Host) {
    let service =
        Service::start_with_remote(config, Some(vec![std::net::Ipv4Addr::LOCALHOST.into()]))
            .await
            .expect("the service starts");
    let host = remote::Host::connect(home, "contract")
        .await
        .expect("a client connects");
    (service, host)
}

pub(crate) async fn served_repo() -> (tempdir::Dir, PathBuf, PathBuf, Service, remote::Host) {
    let (dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    (dir, repo, home, service, host)
}

pub(crate) fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

pub(crate) async fn remote_on_free(host: &remote::Host) -> u16 {
    for _ in 0..5 {
        let port = free_port();
        match host.remote_on(port).await {
            Ok(_) => return port,
            Err(error) if error.contains("already in use") => continue,
            Err(error) => panic!("{error}"),
        }
    }
    panic!("no free port for remote access");
}

pub(crate) fn worktree() -> Workspace {
    Workspace::NewWorktree {
        base: "main".to_owned(),
        branch: None,
    }
}

pub(crate) async fn started_with_full_access(
    project: &remote::Project,
    text: &str,
    workspace: Workspace,
) -> remote::Thread {
    let begun = start(text, workspace, Permissions::FullAccess);
    project.start(begun).await.unwrap()
}

pub(crate) async fn ran_with_full_access(
    project: &remote::Project,
    text: &str,
    workspace: Workspace,
) -> remote::Thread {
    let thread = started_with_full_access(project, text, workspace).await;
    wait(&thread, completed(1)).await;
    thread
}

pub(crate) async fn employed(host: &remote::Host, repo: &Path) -> (Agent, remote::Thread) {
    let agent = host.agent_create(news_bot(repo)).await.unwrap();
    let project = host.project(repo).await.unwrap();
    let thread = project.open(&agent.thread).await.unwrap();
    wait(&thread, completed(1)).await;
    (agent, thread)
}

pub(crate) async fn routine_added(
    host: &remote::Host,
    id: &str,
    title: &str,
    prompt: &str,
) -> meta_harness_core::AddedRoutine {
    let routine = NewRoutine {
        id: Some(id.into()),
        ..every_hour(title, prompt)
    };
    host.agent_routine_add("news-bot", routine).await.unwrap()
}

pub(crate) async fn added_hourly(
    host: &remote::Host,
    title: &str,
    prompt: &str,
) -> meta_harness_core::AddedRoutine {
    let routine = every_hour(title, prompt);
    host.agent_routine_add("news-bot", routine).await.unwrap()
}

pub(crate) async fn permit(host: &remote::Host, mode: Permissions) -> Agent {
    let update = host.agent_update("news-bot", None, None, None, Some(mode), None);
    update.await.unwrap()
}

pub(crate) async fn permit_thread(thread: &remote::Thread, mode: Permissions) {
    thread.set_permissions(mode).await.unwrap();
}

pub(crate) async fn connected_liquid(home: &Path) -> remote::Host {
    let host = remote::Host::connect(home, "liquid").await.unwrap();
    host.for_liquid()
}

pub(crate) async fn task_with(home: &Path, key: &str, value: &str) -> Option<serde_json::Value> {
    let mut tasks = t3_tasks(home).await.into_iter();
    tasks.find(|task| task[key] == value)
}

pub(crate) fn news_bot(root: &Path) -> NewAgent {
    NewAgent {
        name: Some("news-bot".to_owned()),
        root: root.to_string_lossy().into_owned(),
        model: model(),
        permissions: Permissions::FullAccess,
        instructions: "Keep the news page current.".to_owned(),
        request: None,
        thread: None,
        set: Default::default(),
    }
}

pub(crate) async fn rename(host: &remote::Host, title: &str) -> Result<Agent, String> {
    host.agent_update("news-bot", Some(title), None, None, None, None)
        .await
}

pub(crate) async fn tell(thread: &remote::Thread, text: &str) {
    let sent = thread.send_with(text, false, Default::default());
    sent.await.unwrap();
}

pub(crate) fn completed(n: usize) -> impl Fn(&Snapshot) -> bool {
    move |s| {
        s.turns
            .iter()
            .filter(|t| t.status == TurnStatus::Completed && t.checkpoint)
            .count()
            >= n
    }
}

pub(crate) fn every_hour(title: &str, prompt: &str) -> NewRoutine {
    NewRoutine {
        id: None,
        title: title.to_owned(),
        prompt: prompt.to_owned(),
        schedule: Schedule {
            kind: ScheduleKind::Interval,
            every_ms: Some(3_600_000),
            time_of_day: None,
            weekdays: Vec::new(),
            run_at: None,
        },
        delivery: Delivery::Queue,
    }
}

pub(crate) async fn until_running(thread: &remote::Thread) {
    wait(thread, |s| {
        s.turns.iter().any(|t| t.status == TurnStatus::Running)
    })
    .await;
}

pub(crate) async fn settle<T>(what: &str, mut step: impl AsyncFnMut() -> Option<T>) -> T {
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Some(found) = step().await {
                return found;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("not {what} within a minute"))
}

pub(crate) fn shared_remote(dir: &Path) -> (PathBuf, String) {
    let origin = dir.join("origin.git");
    git(dir, &["init", "-q", "--bare", "-b", "main", "origin.git"]);
    let seed = dir.join("seed");
    seed_repo(&seed);
    git(&seed, &["push", "-q", &origin.to_string_lossy(), "main"]);
    let transport = dir.join("fake-ssh");
    std::fs::write(
        &transport,
        "#!/bin/sh\nfor last; do :; done\nexec sh -c \"$last\"\n",
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&transport, std::fs::Permissions::from_mode(0o755)).unwrap();
    let url = format!("git@example.invalid:{}", origin.display());
    (origin, url)
}

pub(crate) fn clone_project(dir: &Path, origin: &Path, url: &str, name: &str) -> PathBuf {
    let repo = dir.join(name);
    git(dir, &["clone", "-q", &origin.to_string_lossy(), name]);
    git(&repo, &["remote", "set-url", "origin", url]);
    let transport = dir.join("fake-ssh");
    let ssh = format!("'{}'", transport.to_string_lossy().replace('\'', "'\\''"));
    git(&repo, &["config", "core.sshCommand", &ssh]);
    git(&repo, &["config", "user.name", "Contract"]);
    git(&repo, &["config", "user.email", "contract@example.invalid"]);
    repo
}

#[test]
fn cloned_project_can_fetch_through_an_ssh_path_with_spaces_and_quotes() {
    let root = tempdir::Dir::new();
    let dir = root.path().join("team's projects");
    std::fs::create_dir(&dir).unwrap();
    let (origin, url) = shared_remote(&dir);
    let repo = clone_project(&dir, &origin, &url, "project");
    git(&repo, &["fetch", "-q", "origin"]);
}

pub(crate) fn pushed_subject(origin: &Path, branch: &str) -> String {
    let log = Command::new("git")
        .args(["log", "-1", "--format=%s", branch])
        .current_dir(origin)
        .output()
        .unwrap();
    String::from_utf8_lossy(&log.stdout).trim().to_owned()
}

pub(crate) struct Hosts {
    pub(crate) a: (Service, remote::Host),
    pub(crate) b: (Service, remote::Host),
    pub(crate) url_b: String,
}

pub(crate) fn json_file(path: &Path) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

pub(crate) fn assert_refused<T>(result: Result<T, String>, text: &str) {
    let error = result.err().expect("the call is refused");
    assert!(error.contains(text), "{error}");
}

pub(crate) fn upgrade(
    url: &str,
    token: &str,
    headers: &[(&'static str, &str)],
) -> tokio_tungstenite::tungstenite::handshake::client::Request {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    let mut request = url.into_client_request().unwrap();
    request
        .headers_mut()
        .insert("authorization", format!("Bearer {token}").parse().unwrap());
    for (name, value) in headers {
        request.headers_mut().insert(*name, value.parse().unwrap());
    }
    request
}

pub(crate) async fn assert_version_checked(url: &str, token: &str) {
    use tokio_tungstenite::tungstenite::{Error, http::StatusCode};
    let previous = (meta_harness_core::api::API_VERSION - 1).to_string();
    let cases: [&[(&str, &str)]; 3] = [
        &[],
        &[("meta-harness-api", "1")],
        &[("meta-harness-api", &previous)],
    ];
    for headers in cases {
        let refused = match tokio_tungstenite::connect_async(upgrade(url, token, headers)).await {
            Err(Error::Http(response)) => response,
            Ok(_) => panic!("the service admits a client with {headers:?}"),
            Err(other) => panic!("{other}"),
        };
        assert_eq!(refused.status(), StatusCode::UPGRADE_REQUIRED);
        let version = meta_harness_core::api::API_VERSION.to_string();
        assert_eq!(refused.headers()["meta-harness-api"], version.as_str());
    }
}

pub(crate) async fn assert_handshake_cap(address: &str) {
    let idle =
        futures_util::future::join_all((0..32).map(|_| tokio::net::TcpStream::connect(address)))
            .await;
    let mut extra = tokio::net::TcpStream::connect(address).await.unwrap();
    let read = tokio::time::timeout(Duration::from_secs(5), extra.read(&mut [0u8; 1])).await;
    assert_eq!(
        read.expect("closed without waiting for a handshake")
            .unwrap(),
        0,
        "the extra connection is closed"
    );
    drop(idle);
    settle("closed idle connections make room again", async || {
        let answer = tokio_tungstenite::connect_async(format!("ws://{address}")).await;
        matches!(answer, Err(tokio_tungstenite::tungstenite::Error::Http(_))).then_some(())
    })
    .await;
}

pub(crate) async fn invite(host: &remote::Host, kind: ClientKind, access: Access) -> String {
    host.invite(kind, access).await.unwrap()
}

pub(crate) async fn propose_rules(host: &remote::Host) -> u64 {
    host.propose(
        "Test first",
        &[Change::Instruction {
            name: "rules".to_owned(),
            text: Some("Run the tests.".to_owned()),
        }],
    )
    .await
    .unwrap()
}

pub(crate) async fn linked(dir: &Path) -> (Hosts, String) {
    let (home_a, home_b) = (dir.join("a"), dir.join("b"));
    let (a, b) = tokio::join!(start_service(&home_a), start_service(&home_b));
    let (_, port) = tokio::join!(remote_on_free(&a.1), remote_on_free(&b.1));
    let link = Hosts {
        a,
        b,
        url_b: format!("ws://127.0.0.1:{port}"),
    };
    let code = invite(&link.b.1, ClientKind::Host, Access::Auto).await;
    let (name, _) = link
        .a
        .1
        .host_add(&link.url_b, &code, Some(Access::Auto))
        .await
        .unwrap();
    (link, name)
}

pub(crate) fn t3_environments(home: &Path) -> Vec<serde_json::Value> {
    t3_json(home, &["environment", "list", "--json"])
}

pub(crate) fn t3_json(home: &Path, args: &[&str]) -> Vec<serde_json::Value> {
    let output = Command::new(t3())
        .args(args)
        .env("T3CODE_HOME", home.join("t3"))
        .env("T3CODE_TELEMETRY_ENABLED", "false")
        .output()
        .unwrap();
    serde_json::from_slice(&output.stdout).unwrap()
}

pub(crate) async fn announced(stream: &mut remote::Stream<()>) {
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(60), stream.recv())
            .await
            .unwrap()
            .unwrap(),
        Some(())
    );
}

pub(crate) fn set_of(id: &str, servers: &[&str]) -> CapabilitySet {
    CapabilitySet {
        id: id.to_owned(),
        name: id.to_owned(),
        skills: Default::default(),
        servers: servers.iter().map(|name| (*name).to_owned()).collect(),
        switched_off: Default::default(),
    }
}

pub(crate) fn alpha_and_beta() -> [(String, McpServer); 2] {
    ["alpha", "beta"].map(|name| {
        let server = McpServer::Command {
            command: "/bin/cat".to_owned(),
            args: Vec::new(),
            env: Default::default(),
        };
        (name.to_owned(), server)
    })
}

pub(crate) async fn apply_sets(host: &remote::Host, workspace: &str, sets: Vec<CapabilitySet>) {
    let blocks = Blocks {
        mcp_servers: alpha_and_beta().into(),
        ..Default::default()
    };
    let follows = Follows {
        workspace: workspace.to_owned(),
        name: workspace.to_owned(),
    };
    let sets = Sets {
        default: sets.first().map(|set| set.id.clone()),
        sets,
        ..Sets::default()
    };
    host.apply(follows, blocks, Some(&sets), Choices::default())
        .await
        .unwrap();
}

pub(crate) async fn on_set(thread: &remote::Thread, set: ThreadSet, servers: &[&str]) {
    let wanted = ThreadTools {
        set,
        changes: Default::default(),
        pending: false,
        reaches_lost: false,
    };
    settle(&format!("{wanted:?}"), async || {
        let shown = thread.snapshot().await.unwrap().tools;
        (shown.as_ref() == Some(&wanted)).then_some(())
    })
    .await;
    let given = if servers.is_empty() {
        &["#none"]
    } else {
        servers
    };
    let on: serde_json::Map<_, _> = given
        .iter()
        .map(|name| ((*name).to_owned(), json!(true)))
        .collect();
    assert_eq!(overrides(thread).await, json!(on), "{wanted:?}");
}

pub(crate) async fn overrides(thread: &remote::Thread) -> serde_json::Value {
    let record = thread.record().await.unwrap();
    let servers = record["thread"]["toolOverrides"]["mcpServers"].as_object();
    json!(servers.cloned().unwrap_or_default())
}

pub(crate) fn t3_session(home: &Path) -> (String, String) {
    let runtime = json_file(&home.join("t3/userdata/server-runtime.json"));
    let origin = runtime["origin"].as_str().unwrap().to_owned();
    let issued = Command::new(t3())
        .args(["auth", "session", "issue", "--ttl", "5m", "--token-only"])
        .env("T3CODE_HOME", home.join("t3"))
        .env("T3CODE_TELEMETRY_ENABLED", "false")
        .output()
        .unwrap();
    let token = String::from_utf8(issued.stdout).unwrap();
    (origin, token.trim().to_owned())
}

pub(crate) async fn t3_get(home: &Path, path: &str) -> serde_json::Value {
    let (origin, token) = t3_session(home);
    let request = reqwest::Client::new().get(format!("{origin}{path}"));
    let request = request.header("x-t3-orchestration-protocol", "2");
    let answer = request.bearer_auth(token).send().await.unwrap();
    let (status, text) = (answer.status(), answer.text().await.unwrap());
    assert!(status.is_success(), "{path}: {status} {text}");
    serde_json::from_str(&text).unwrap()
}

pub(crate) async fn t3_call(
    home: &Path,
    tag: &str,
    payload: serde_json::Value,
) -> serde_json::Value {
    t3_calls(home, tag, vec![payload]).await.remove(0)
}

pub(crate) async fn t3_calls(
    home: &Path,
    tag: &str,
    payloads: Vec<serde_json::Value>,
) -> Vec<serde_json::Value> {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    let (origin, token) = t3_session(home);
    let url = format!(
        "{}/ws?orchestrationProtocol=2",
        origin.replacen("http", "ws", 1)
    );
    let request = upgrade(&url, &token, &[]);
    let (mut socket, _) = tokio_tungstenite::connect_async(request).await.unwrap();
    let mut answers = Vec::new();
    for (number, payload) in payloads.into_iter().enumerate() {
        let id = number.to_string();
        let call =
            json!({"_tag": "Request", "id": id, "tag": tag, "payload": payload, "headers": []});
        socket
            .send(Message::Text(call.to_string().into()))
            .await
            .unwrap();
        let answer = loop {
            let Message::Text(text) = socket.next().await.unwrap().unwrap() else {
                continue;
            };
            let received: serde_json::Value = serde_json::from_str(&text).unwrap();
            let frames = received.as_array().cloned().unwrap_or(vec![received]);
            let Some(frame) = frames.iter().find(|frame| frame["requestId"] == id) else {
                continue;
            };
            if frame["_tag"] == "Chunk" {
                break frame["values"][0].clone();
            }
            assert_eq!(frame["exit"]["_tag"], "Success", "{tag}: {frame}");
            break frame["exit"]["value"].clone();
        };
        answers.push(answer);
    }
    answers
}

pub(crate) async fn t3_tasks(home: &Path) -> Vec<serde_json::Value> {
    let list = t3_call(home, "scheduledTasks.subscribe", json!({})).await;
    list["tasks"].as_array().unwrap().clone()
}

pub(crate) async fn stamp_of(host: &remote::Host, id: &str) -> String {
    let listed = host.watch_scheduled_tasks().await.unwrap().current().tasks;
    let live = listed.into_iter().find(|task| task.automation.id == id);
    live.map_or("2026-01-01T00:00:00.000Z".into(), |task| {
        task.automation.created_at
    })
}

pub(crate) async fn run_live(thread: &remote::Thread, id: &str) -> Result<(), String> {
    let listed = thread.automations().await?.current();
    let live = listed.into_iter().find(|routine| routine.id == id);
    let created = live.map_or("2026-01-01T00:00:00.000Z".into(), |routine| {
        routine.created_at
    });
    thread.run_automation_now(id, &created).await
}

pub(crate) trait Adopting {
    async fn adopt_agent(&self, thread: &str, carry: &AgentCarry) -> Result<(), String>;
}

impl Adopting for remote::Host {
    async fn adopt_agent(&self, thread: &str, carry: &AgentCarry) -> Result<(), String> {
        static JOBS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let job = JOBS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.transfer_agent(thread, &format!("adopted-{job}"), carry)
            .await
    }
}
