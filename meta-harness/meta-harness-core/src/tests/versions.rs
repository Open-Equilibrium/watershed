use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::capabilities::{approve, keys};
use super::config::Fixture;
use super::{executable, put, read};
use crate::config::versions::Registry;
use crate::config::{Change, Checker, McpServer, ServerVersion, ValueKind};

const HOUR_MS: u64 = 60 * 60 * 1000;

const NPM: &str = r#"echo '{"version":"1.3.0","time":{"1.3.0":"2026-12-01T10:00:00.000Z"}}'"#;
const UV: &str = "echo 'Demo_Server==2.0.0 \\'";

fn server(name: &str, command: &str, args: &str, env: &[&str]) -> Change {
    Change::McpServer {
        name: name.to_owned(),
        server: Some(McpServer::Command {
            command: command.to_owned(),
            args: args.split_whitespace().map(str::to_owned).collect(),
            env: keys(env),
        }),
    }
}

struct Host {
    fixture: Fixture,
    registry: Registry,
}

impl Host {
    fn new(servers: Vec<Change>) -> Self {
        let fixture = Fixture::new();
        approve(&fixture.store, servers);
        let bin = fixture.dir().join("bin");
        std::fs::create_dir(&bin).unwrap();
        for program in ["cat", "ls", "pwd", "sed", "sleep", "tr"] {
            let found = ["/usr/bin", "/bin"].map(|folder| Path::new(folder).join(program));
            let found = found.iter().find(|path| path.exists()).unwrap();
            std::os::unix::fs::symlink(found, bin.join(program)).unwrap();
        }
        let path = bin.into_os_string();
        let checker = Checker {
            path: Some(path),
            timeout: Duration::from_secs(20),
        };
        let registry = Registry {
            checker,
            folder: fixture.dir().join("version-check"),
        };
        Self { fixture, registry }
    }

    fn log(&self, program: &str) -> PathBuf {
        self.fixture.dir().join(format!("{program}.log"))
    }

    fn install(&self, program: &str, answer: &str) {
        let script = format!(
            "#!/bin/sh\n{{ echo \"run $*\"; echo \"in $(pwd)\"; echo \"with $(ls -A | tr '\\n' ' ')\"; \
             sed 's/^/read /'; }} >> '{}'\n{answer}\n",
            self.log(program).display()
        );
        executable(&self.fixture.dir().join("bin").join(program), &script);
    }

    fn runs(&self, program: &str) -> usize {
        let log = std::fs::read_to_string(self.log(program)).unwrap_or_default();
        log.lines().filter(|line| line.starts_with("run ")).count()
    }

    async fn look(&self) {
        self.registry.look(&self.fixture.store).await.unwrap();
    }

    fn versions(&self) -> BTreeMap<String, ServerVersion> {
        self.fixture.store.versions().unwrap().servers
    }

    fn switch(&self, on: bool) {
        self.fixture.store.check_versions(on).unwrap();
        assert_eq!(self.fixture.reopen().versions().unwrap().check, on);
    }

    fn age(&self, by: u64) {
        let query = format!("UPDATE package_version SET checked_ms = checked_ms - {by}");
        self.fixture.raw().execute(&query, []).unwrap();
    }
}

#[test]
fn only_an_exact_version_of_a_registry_package_is_a_fixed_version() {
    let host = Host::new(vec![server("s", "node", "", &[])]);
    let current = |command: &str, args: &str| {
        approve(&host.fixture.store, vec![server("s", command, args, &[])]);
        let found = host.versions().remove("s");
        found.map(|version| (version.package, version.current))
    };
    for (command, args, package, version) in [
        ("npx", "demo@1.2.3", "demo", "1.2.3"),
        (
            "npx",
            "-y @acme/demo@1.2.3-rc.1 --registry x",
            "@acme/demo",
            "1.2.3-rc.1",
        ),
        ("npx", "--yes demo@0.0.1", "demo", "0.0.1"),
        ("uvx", "demo-server==1.2.3 --stdio", "demo-server", "1.2.3"),
        (
            "uvx",
            "demo.server@2026.7rc1.post2",
            "demo.server",
            "2026.7rc1.post2",
        ),
    ] {
        let expected = (package.to_owned(), version.to_owned());
        assert_eq!(current(command, args), Some(expected), "{args:?}");
    }
    for (command, args) in [
        ("npx", "demo"),
        ("npx", "@acme/demo"),
        ("npx", "demo@latest"),
        ("npx", "demo@^1.2.3"),
        ("npx", "demo@1.2"),
        ("npx", "demo@npm:other@1.2.3"),
        ("npx", "acme/demo@1.2.3"),
        ("npx", "./demo@1.2.3"),
        ("npx", "demo@1.2.3-a.tgz"),
        ("npx", "demo.tgz@1.2.3"),
        ("npx", "--registry=https://x demo@1.2.3"),
        ("npx", "--demo@1.2.3"),
        ("npx", "-y"),
        ("uvx", "demo==1.2.*"),
        ("uvx", "demo>=1.2.3"),
        ("uvx", "demo@1.2.3-a.tgz"),
        ("uvx", "--from demo==1.2.3 demo"),
        ("uvx", "-r==1.2.3"),
        ("node", "demo@1.2.3"),
    ] {
        assert_eq!(current(command, args), None, "{args:?}");
    }
}

#[tokio::test]
async fn a_check_sends_only_the_package_name_and_reads_no_project_configuration() {
    let host = Host::new(vec![
        server(
            "web",
            "npx",
            "-y @acme/demo@1.2.3 --key=private",
            &["TOKEN"],
        ),
        server("again", "npx", "@acme/demo@1.3.0", &[]),
        server("py", "uvx", "demo-server==1.2.3 --key=private", &[]),
        server("loose", "npx", "loose-package", &[]),
    ]);
    host.install("npm", NPM);
    host.install("uv", UV);
    put(host.registry.folder.join(".npmrc"), "registry=https://x");
    put(host.registry.folder.join("sub/pyproject.toml"), "");
    host.look().await;

    let folder = std::fs::canonicalize(&host.registry.folder).unwrap();
    let rest = format!("in {}\nwith package.json uv.toml \n", folder.display());
    assert_eq!(
        read(&host.log("npm")),
        format!(
            "run view --json --color=false --workspaces=false --update-notifier=false \
             --fetch-retries=0 --logs-max=0 -- @acme/demo version time\n{rest}"
        )
    );
    assert_eq!(
        read(&host.log("uv")),
        format!(
            "run pip compile --no-deps --no-build --no-python-downloads --no-header \
             --no-annotate --color never -\n{rest}read demo-server"
        )
    );
    let versions = host.versions();
    assert_eq!(versions.keys().collect::<Vec<_>>(), ["again", "py", "web"]);
    let web = &versions["web"];
    assert_eq!(
        (
            web.package.as_str(),
            web.current.as_str(),
            web.latest.as_deref()
        ),
        ("@acme/demo", "1.2.3", Some("1.3.0"))
    );
    assert_eq!(web.released_ms, Some(1_796_119_200_000));
    assert!(web.checked_ms.is_some() && web.error.is_none(), "{web:?}");
    assert_eq!(versions["again"].latest.as_deref(), Some("1.3.0"));
    let py = &versions["py"];
    assert_eq!(
        (py.latest.as_deref(), py.released_ms),
        (Some("2.0.0"), None)
    );
    assert!(web.newer && py.newer);
}

#[tokio::test]
async fn a_failed_check_says_so_asks_nobody_else_and_keeps_the_version_found_before() {
    let host = Host::new(vec![server("web", "npx", "demo@1.2.3", &[])]);
    let failure = async |host: &Host| {
        host.look().await;
        host.versions().remove("web").unwrap().error.unwrap()
    };
    let missing = failure(&host).await;
    assert!(missing.contains("npm is not installed"), "{missing}");

    host.install("npm", NPM);
    host.age(HOUR_MS);
    host.look().await;
    assert_eq!(host.versions()["web"].error, None);
    host.install("uv", UV);
    for (times, answer) in [
        "echo '{\"version\":\"9.9.9\"}'; echo 'https://user:token@registry' >&2; exit 1",
        "echo 'https://user:token@registry'",
        r#"echo '{"version":"--registry=https://user:token@x"}'"#,
        r#"echo '{"error":{"code":"E404"}}'"#,
    ]
    .into_iter()
    .enumerate()
    {
        host.install("npm", answer);
        host.age(24 * HOUR_MS);
        let error = failure(&host).await;
        assert!(error.starts_with("Couldn't check"), "{answer}: {error}");
        assert!(!error.contains("token"), "{answer}: {error}");
        assert_eq!(host.runs("npm"), times + 2, "{answer}");
    }
    assert_eq!(host.runs("uv"), 0);
    let web = &host.versions()["web"];
    assert_eq!(web.latest.as_deref(), Some("1.3.0"));
}

#[tokio::test]
async fn an_endless_answer_ends_the_check_at_the_output_cap_and_not_at_the_time_limit() {
    let host = Host::new(vec![server("web", "npx", "demo@1.2.3", &[])]);
    let written = host.fixture.dir().join("written");
    let kilobyte = "9".repeat(1023);
    host.install(
        "npm",
        &format!(
            "trap '' PIPE; n=0; while echo {kilobyte} 2>/dev/null; do n=$((n+1)); done; \
             echo $n > '{}'; exit 1",
            written.display()
        ),
    );
    host.look().await;
    let error = host.versions()["web"].error.clone().unwrap();
    assert_eq!(error, "Couldn't check: npm reported an error.");
    let kilobytes: u64 = read(&written).lines().last().unwrap().parse().unwrap();
    assert!((4096..8192).contains(&kilobytes), "{kilobytes} KiB");
}

#[tokio::test]
async fn a_check_that_hangs_ends_with_every_process_it_started() {
    let mut host = Host::new(vec![server("web", "npx", "demo@1.2.3", &[])]);
    let pid = host.fixture.dir().join("pid");
    host.install(
        "npm",
        &format!("sleep 60 & echo $! > '{}'; wait", pid.display()),
    );
    host.registry.checker.timeout = Duration::from_secs(1);
    host.look().await;
    let error = host.versions()["web"].error.clone().unwrap();
    assert!(error.starts_with("Couldn't check"), "{error}");
    let pid = read(&pid).trim().to_owned();
    super::until(format!("the end of process {pid}"), || {
        let shown = std::process::Command::new("ps")
            .args(["-o", "stat=", "-p", &pid])
            .output();
        let state = String::from_utf8(shown.unwrap().stdout).unwrap();
        state.trim().is_empty() || state.starts_with('Z')
    })
    .await;
}

#[tokio::test]
async fn a_package_is_asked_for_once_a_day_and_never_while_the_check_is_off() {
    let host = Host::new(vec![server("web", "npx", "demo@1.2.3", &[])]);
    host.install("npm", NPM);
    host.switch(false);
    host.look().await;
    assert_eq!(host.runs("npm"), 0);
    assert_eq!(host.versions()["web"].checked_ms, None);

    host.switch(true);
    tokio::select! {
        () = host.registry.keep_looking(&host.fixture.store, Duration::from_millis(10)) => {}
        () = super::until("a check".to_owned(), || host.versions()["web"].latest.is_some()) => {}
    }
    host.age(23 * HOUR_MS);
    host.look().await;
    assert_eq!(host.runs("npm"), 1);
    host.age(HOUR_MS);
    host.look().await;
    assert_eq!(host.runs("npm"), 2);

    host.install("npm", "exit 1");
    host.age(24 * HOUR_MS);
    host.look().await;
    host.look().await;
    assert_eq!(host.runs("npm"), 3);
    host.age(HOUR_MS);
    host.switch(false);
    host.look().await;
    assert_eq!(host.runs("npm"), 3);
    host.switch(true);
    host.look().await;
    assert_eq!(host.runs("npm"), 4);
}

#[tokio::test]
async fn a_server_that_sets_its_own_registry_is_not_asked_for_at_the_hosts() {
    let host = Host::new(vec![
        server("web", "npx", "@acme/a@1.2.3", &["NPM_CONFIG_REGISTRY"]),
        server("py", "uvx", "acme-b==1.2.3", &["UV_DEFAULT_INDEX"]),
    ]);
    host.install("npm", NPM);
    host.install("uv", UV);
    host.look().await;
    assert_eq!((host.runs("npm"), host.runs("uv")), (0, 0));
    for (name, version) in host.versions() {
        let error = version.error.unwrap();
        assert!(error.starts_with("Couldn't check"), "{name}: {error}");
    }
}

#[tokio::test]
async fn a_new_servers_package_gets_its_current_version_and_nothing_else_changes() {
    let host = Host::new(vec![server("other", "node", "", &[])]);
    host.install("npm", NPM);
    host.install("uv", UV);
    let fix = async |command: &str, args: &str, env: &[&str]| {
        let Change::McpServer { server, .. } = server("s", command, args, env) else {
            unreachable!()
        };
        let fixed = host.registry.fix(&host.fixture.store, server.unwrap());
        fixed.await.map(|server| match server {
            McpServer::Command { args, .. } => args.join(" "),
            McpServer::Url { .. } => unreachable!(),
        })
    };
    for (command, args, fixed) in [
        (
            "npx",
            "-y @acme/demo --stdio",
            "-y @acme/demo@1.3.0 --stdio",
        ),
        ("uvx", "demo-server", "demo-server@2.0.0"),
    ] {
        assert_eq!(fix(command, args, &["TOKEN"]).await.unwrap(), fixed);
    }
    for (command, args) in [
        ("npx", "demo@1.2.3"),
        ("npx", "demo@latest"),
        ("npx", "-p demo run"),
        ("npx", "./demo"),
        ("uvx", "--from demo run"),
        ("node", "demo"),
        ("npx", ""),
    ] {
        assert_eq!(fix(command, args, &[]).await.unwrap(), args, "{command}");
    }
    assert_eq!((host.runs("npm"), host.runs("uv")), (1, 1));

    let refused = async |env: &[&str]| fix("npx", "demo", env).await.unwrap_err();
    assert!(
        refused(&["NPM_CONFIG_REGISTRY"])
            .await
            .contains("another registry")
    );
    host.switch(false);
    assert!(refused(&[]).await.contains("does not look for versions"));
    assert_eq!(host.runs("npm"), 1);
    host.switch(true);
    host.install("npm", "exit 1");
    assert!(refused(&[]).await.starts_with("Couldn't check"));
}

#[test]
fn stored_values_survive_only_a_new_version_of_the_same_package() {
    let npx = |args: &str, env: &[&str]| server("s", "npx", args, env);
    let uvx = |args: &str| server("s", "uvx", args, &["TOKEN"]);
    let before = || npx("-y @acme/demo@1.2.3 --stdio", &["TOKEN"]);
    let kept = |from: Change, to: Change| {
        let store = Fixture::new();
        let store = &store.store;
        approve(store, vec![from]);
        store
            .set_value("s", ValueKind::Env, "TOKEN", "fake")
            .unwrap();
        approve(store, vec![to]);
        let held = |store: &crate::store::Store| !store.current().unwrap().values.is_empty();
        let kept = held(store);
        approve(store, vec![super::config::instruction("later", "text")]);
        assert_eq!(held(store), kept);
        kept
    };
    for (from, to) in [
        (
            before(),
            npx("-y @acme/demo@2.0.0-rc.1 --stdio", &["TOKEN"]),
        ),
        (uvx("demo==1.2.3"), uvx("demo==1.3")),
        (uvx("demo@1.2.3"), uvx("demo@1.1.0")),
    ] {
        assert!(kept(from, to.clone()), "{to:?}");
    }
    for to in [
        npx("-y @acme/other@1.2.4 --stdio", &["TOKEN"]),
        npx("-y @evil/demo@1.2.4 --stdio", &["TOKEN"]),
        npx("-y @acme/demo@1.2.4 --http", &["TOKEN"]),
        npx("-y @acme/demo@1.2.4 --stdio --more", &["TOKEN"]),
        npx("@acme/demo@1.2.4 --stdio", &["TOKEN"]),
        npx("-y @acme/demo --stdio", &["TOKEN"]),
        npx("-y @acme/demo@latest --stdio", &["TOKEN"]),
        npx("-y @acme/demo@https://x/1.2.4.tgz --stdio", &["TOKEN"]),
        npx("-y @acme/demo@1.2.4 --stdio", &["OTHER"]),
        npx(
            "-y @acme/demo@1.2.4 --stdio",
            &["TOKEN", "NPM_CONFIG_REGISTRY"],
        ),
        server("s", "bunx", "-y @acme/demo@1.2.4 --stdio", &["TOKEN"]),
        server("s", "/tmp/npx", "-y @acme/demo@1.2.4 --stdio", &["TOKEN"]),
    ] {
        assert!(!kept(before(), to.clone()), "{to:?}");
    }
    assert!(!kept(uvx("demo==1.2.3"), uvx("demo@1.2.4")));
}
