use meta_harness_core::{
    AcpAgent, ModelChoice, Permissions, ServiceConfig, Snapshot, StartThread, Workspace, remote,
};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub(crate) const AGENT: &str = "scripted";

pub(crate) fn t3() -> PathBuf {
    PathBuf::from(
        std::env::var_os("META_HARNESS_T3")
            .expect("META_HARNESS_T3 names the pinned t3 executable"),
    )
}

#[cfg(unix)]
fn python() -> PathBuf {
    PathBuf::from("/usr/bin/python3")
}

#[cfg(windows)]
fn python() -> PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|dir| dir.join("python.exe"))
        .find(|candidate| candidate.is_file())
        .expect("Python is on PATH")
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

pub(crate) fn agents(home: &Path) -> Vec<AcpAgent> {
    let script = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../meta-harness-core/tests/fixtures/scripted_acp_agent.py");
    vec![AcpAgent {
        id: AGENT.to_owned(),
        command: python(),
        args: vec![
            script.to_string_lossy().into_owned(),
            home.to_string_lossy().into_owned(),
        ],
        models: vec![AGENT.to_owned()],
    }]
}

pub(crate) fn without_own_providers(t3_home: &Path) {
    let settings = t3_home.join("userdata/settings.json");
    if settings.exists() {
        return;
    }
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    std::fs::write(settings, include_str!("../fixtures/t3_settings.json")).unwrap();
}

pub(crate) fn service_config(home: &Path) -> ServiceConfig {
    without_own_providers(&home.join("t3"));
    ServiceConfig {
        home: home.to_owned(),
        t3: t3(),
        relay: PathBuf::from("meta"),
        liq: PathBuf::from("liq"),
        acp_agents: agents(home),
    }
}

pub(crate) fn trial_copies(home: &Path) -> Vec<PathBuf> {
    let mut copied = Vec::new();
    for folder in [home.to_owned(), home.join("t3/userdata")] {
        let copies = folder.join("before-update");
        std::fs::create_dir_all(&copies).unwrap();
        std::fs::write(copies.join("copied-by-meta-harness"), "").unwrap();
        for entry in std::fs::read_dir(folder).unwrap() {
            let entry = entry.unwrap();
            if entry.file_name().to_string_lossy().contains(".sqlite") {
                let copy = copies.join(entry.file_name());
                std::fs::copy(entry.path(), &copy).unwrap();
                assert!(std::fs::read(entry.path()).unwrap() == std::fs::read(copy).unwrap());
                copied.push(entry.path());
            }
        }
    }
    std::fs::create_dir_all(home.join("before-update/checking")).unwrap();
    copied
}

pub(crate) fn model() -> ModelChoice {
    ModelChoice {
        instance: AGENT.into(),
        model: AGENT.into(),
        options: vec![],
    }
}

pub(crate) fn start(text: &str, workspace: Workspace, permissions: Permissions) -> StartThread {
    StartThread {
        message_id: None,
        thread: None,
        device_calls: false,
        title: None,
        set: Default::default(),
        changes: Default::default(),
        outgoing: Default::default(),
        text: text.to_owned(),
        model: model(),
        workspace,
        permissions,
    }
}

pub(crate) async fn wait(thread: &remote::Thread, done: impl Fn(&Snapshot) -> bool) -> Snapshot {
    let waited = tokio::time::timeout(
        Duration::from_secs(if cfg!(windows) { 120 } else { 60 }),
        async {
            loop {
                let (snapshot, mut events) = thread.subscribe().await.unwrap();
                if done(&snapshot) {
                    return snapshot;
                }
                let _ = events.recv().await;
            }
        },
    )
    .await;
    match waited {
        Ok(snapshot) => snapshot,
        Err(_) => panic!("thread did not settle: {:#?}", thread.snapshot().await),
    }
}

#[cfg(unix)]
pub(crate) mod running;

pub(crate) mod tempdir {
    pub struct Dir(std::path::PathBuf);

    impl Dir {
        pub fn new() -> Self {
            let mut bytes = [0u8; 8];
            getrandom::fill(&mut bytes).unwrap();
            let path = std::env::temp_dir().join(format!("mh-{:016x}", u64::from_ne_bytes(bytes)));
            std::fs::create_dir(&path).unwrap();
            #[cfg(unix)]
            let path = path.canonicalize().unwrap();
            Self(path)
        }

        pub fn path(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            #[cfg(unix)]
            super::running::end_all(&self.0);
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
