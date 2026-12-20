use super::*;

pub(crate) const AGENT: &str = "scripted";

pub(crate) fn t3() -> PathBuf {
    PathBuf::from(
        std::env::var_os("META_HARNESS_T3")
            .expect("META_HARNESS_T3 names the pinned t3 executable"),
    )
}

pub(crate) fn transfer() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    format!(
        "{:016x}{:016x}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )
}

pub(crate) fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(dir)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

pub(crate) fn seed_repo(repo: &Path) {
    std::fs::create_dir(repo).unwrap();
    git(repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("README.md"), "contract\n").unwrap();
    git(repo, &["config", "user.name", "Contract"]);
    git(repo, &["config", "user.email", "contract@example.invalid"]);
    git(repo, &["add", "."]);
    git(repo, &["commit", "-qm", "start"]);
}

pub(crate) fn fixture() -> (tempdir::Dir, PathBuf, PathBuf) {
    let dir = tempdir::Dir::new();
    let repo = dir.path().join("repo");
    seed_repo(&repo);
    let home = dir.path().join("t3");
    (dir, repo, home)
}

pub(crate) async fn host(home: &Path) -> Host {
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

pub(crate) fn agents(home: &Path) -> Vec<AcpAgent> {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/scripted_acp_agent.py");
    vec![AcpAgent {
        id: AGENT.to_owned(),
        command: PathBuf::from("/usr/bin/python3"),
        args: vec![
            script.to_string_lossy().into_owned(),
            home.to_string_lossy().into_owned(),
        ],
        models: vec![AGENT.to_owned()],
    }]
}

pub(crate) fn service_config(home: &Path) -> ServiceConfig {
    ServiceConfig {
        home: home.to_owned(),
        t3: t3(),
        acp_agents: agents(home),
    }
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

pub(crate) fn news_bot(root: &Path) -> NewAgent {
    NewAgent {
        name: Some("news-bot".to_owned()),
        root: root.to_string_lossy().into_owned(),
        model: start("", Workspace::Checkout, Permissions::FullAccess).model,
        permissions: Permissions::FullAccess,
        instructions: "Keep the news page current.".to_owned(),
        request: None,
        thread: None,
    }
}

pub(crate) fn start(text: &str, workspace: Workspace, permissions: Permissions) -> StartThread {
    StartThread {
        message_id: None,
        thread: None,
        title: None,
        outgoing: Default::default(),
        text: text.to_owned(),
        model: ModelChoice {
            instance: AGENT.to_owned(),
            model: AGENT.to_owned(),
            options: Vec::new(),
        },
        workspace,
        permissions,
    }
}

pub(crate) async fn wait(thread: &remote::Thread, done: impl Fn(&Snapshot) -> bool) -> Snapshot {
    let waited = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let (snapshot, mut events) = thread.subscribe().await.unwrap();
            if done(&snapshot) {
                return snapshot;
            }
            let _ = events.recv().await;
        }
    })
    .await;
    match waited {
        Ok(snapshot) => snapshot,
        Err(_) => panic!("not there within a minute: {:#?}", thread.snapshot().await),
    }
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
        title: title.to_owned(),
        prompt: prompt.to_owned(),
        schedule: Schedule {
            kind: ScheduleKind::Interval,
            every_ms: Some(3_600_000),
            time_of_day: None,
            weekdays: Vec::new(),
            run_at: None,
        },
    }
}

pub(crate) async fn until_running(thread: &remote::Thread) {
    wait(thread, |s| {
        s.turns.iter().any(|t| t.status == TurnStatus::Running)
    })
    .await;
}

pub(crate) async fn settle<'a, A, T, F, Fut>(arg: &'a A, what: &str, mut step: F) -> T
where
    F: FnMut(&'a A) -> Fut,
    Fut: std::future::Future<Output = Option<T>>,
{
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Some(found) = step(arg).await {
                return found;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("not {what} within a minute"))
}

pub(crate) mod tempdir {
    pub struct Dir(std::path::PathBuf);

    impl Dir {
        pub fn new() -> Self {
            let path = std::env::temp_dir().join(format!("mh-{}", super::transfer()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir(&path).unwrap();
            Self(path.canonicalize().unwrap())
        }

        pub fn path(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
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
    let ssh = dir.join("fake-ssh").to_string_lossy().into_owned();
    git(&repo, &["config", "core.sshCommand", &ssh]);
    git(&repo, &["config", "user.name", "Contract"]);
    git(&repo, &["config", "user.email", "contract@example.invalid"]);
    repo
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

pub(crate) async fn two_hosts(
    dir: &Path,
) -> ((Service, remote::Host), (Service, remote::Host), String) {
    let (a, b) = (dir.join("a"), dir.join("b"));
    let ((a_service, a), (b_service, b)) = tokio::join!(start_service(&a), start_service(&b));
    let (_, port_b) = tokio::join!(remote_on_free(&a), remote_on_free(&b));
    (
        (a_service, a),
        (b_service, b),
        format!("ws://127.0.0.1:{port_b}"),
    )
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
}

pub(crate) async fn invite(host: &remote::Host, kind: ClientKind, access: Access) -> String {
    host.invite(kind, access).await.unwrap()
}

pub(crate) async fn propose_rules(host: &remote::Host) -> u64 {
    host.propose(
        "Test first",
        vec![Change::Instruction {
            name: "rules".to_owned(),
            text: Some("Run the tests.".to_owned()),
        }],
    )
    .await
    .unwrap()
}

pub(crate) async fn linked(dir: &Path) -> (Hosts, String) {
    let (a, b, url_b) = two_hosts(dir).await;
    let link = Hosts { a, b, url_b };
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
