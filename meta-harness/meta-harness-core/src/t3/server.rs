use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::BoxFuture;
use tokio::sync::watch;

use crate::util::lock;

pub fn t3_version() -> &'static str {
    include_str!("../../../t3.lock")
        .lines()
        .find_map(|line| line.strip_prefix("version "))
        .map_or("", str::trim)
}

pub(crate) fn serve_args() -> [&'static str; 5] {
    [
        "serve",
        "--host",
        "127.0.0.1",
        "--no-browser",
        "--tailscale-serve",
    ]
}

pub(crate) const QUIET_ENV: [(&str, &str); 2] = [
    ("T3CODE_TELEMETRY_ENABLED", "false"),
    ("T3CODE_OTEL_SDK_DISABLED", "true"),
];

pub(crate) struct Server {
    process: Process,
    pub origin: String,
    home: PathBuf,
    binary: PathBuf,
}

impl Server {
    pub async fn start(binary: &Path, home: &Path) -> Result<Self, String> {
        let runtime = home.join("userdata").join("server-runtime.json");
        let (image, base) = (binary.to_owned(), home.to_owned());
        let clear = move || {
            let ended = stop_left_behind(&image, &base);
            crate::platform::end_leftovers(&home_variable(&base), ended);
        };
        tokio::task::spawn_blocking(clear)
            .await
            .map_err(|e| e.to_string())?;
        for attempt in 1..=START_ATTEMPTS {
            let _ = tokio::fs::remove_file(&runtime).await;
            let mut command = std::process::Command::new(binary);
            command
                .args(serve_args())
                .arg("--base-dir")
                .arg(home)
                .current_dir(home)
                .env(HOME, home)
                .envs(QUIET_ENV)
                .env_remove(crate::relay::THREAD)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            #[cfg(unix)]
            std::os::unix::process::CommandExt::process_group(&mut command, 0);
            let keeper = Keeper::ready(home)
                .map_err(|e| format!("Could not start a thread to watch T3: {e}"))?;
            let mut child = crate::spawn_alone(|| command.spawn())
                .map_err(|e| format!("Could not start T3 at {}: {e}", binary.display()))?;
            let Some(tree) = crate::platform::hold_tree(child.id()) else {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Could not hold T3 and its agents in one job".to_owned());
            };
            let process = keeper.keep(child, tree);
            match wait_for_origin(&runtime, &process).await? {
                Some(origin) => {
                    return Ok(Self {
                        process,
                        origin,
                        home: home.to_owned(),
                        binary: binary.to_owned(),
                    });
                }
                None if attempt < START_ATTEMPTS => continue,
                None => break,
            }
        }
        Err(format!(
            "T3 {} ended {START_ATTEMPTS} times before it listened",
            t3_version()
        ))
    }

    pub fn issuer(
        &self,
    ) -> impl Fn() -> BoxFuture<'static, Result<String, String>> + Send + Sync + 'static {
        let (binary, home) = (self.binary.clone(), self.home.clone());
        move || Box::pin(super::cli::issue(binary.clone(), home.clone()))
    }

    #[cfg(all(test, unix))]
    pub fn runs(&self) -> bool {
        self.process.runs()
    }

    pub async fn stop(&mut self) {
        self.process.signal(crate::platform::terminate);
        let ended = self.process.reached(Stage::Ended);
        if tokio::time::timeout(STOP_LIMIT, ended).await.is_err() {
            self.process.signal(crate::platform::kill);
        }
        let cleared = self.process.reached(Stage::Cleared);
        if tokio::time::timeout(CLEAR_LIMIT, cleared).await.is_err() {
            self.process.give_up();
        }
    }
}

const STOP_LIMIT: Duration = Duration::from_secs(5);
const CLEAR_LIMIT: Duration = Duration::from_secs(10);

const HOME: &str = "T3CODE_HOME";

fn home_variable(home: &Path) -> OsString {
    let mut variable = OsString::from(HOME);
    variable.push("=");
    variable.push(home);
    variable
}

#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Stage {
    Running,
    Ended,
    Cleared,
}

struct Process {
    pid: u32,
    held: Arc<Mutex<bool>>,
    stage: watch::Receiver<Stage>,
    keeper: Option<std::thread::JoinHandle<()>>,
}

type Started = (std::process::Child, crate::platform::Tree);

struct Keeper {
    give: std::sync::mpsc::Sender<Started>,
    held: Arc<Mutex<bool>>,
    stage: watch::Receiver<Stage>,
    thread: std::thread::JoinHandle<()>,
}

impl Keeper {
    fn ready(home: &Path) -> std::io::Result<Self> {
        let (give, given) = std::sync::mpsc::channel::<Started>();
        let (reach, stage) = watch::channel(Stage::Running);
        let held = Arc::new(Mutex::new(true));
        let (variable, holds) = (home_variable(home), held.clone());
        let keep = move || {
            let Ok((mut child, tree)) = given.recv() else {
                return;
            };
            {
                let _tree = tree;
                crate::platform::wait_unreaped(&mut child);
            }
            let _ = reach.send(Stage::Ended);
            crate::platform::end_leftovers(&variable, Some(child.id()));
            {
                let mut holds = lock(&holds);
                *holds = false;
                let _ = child.try_wait();
            }
            let _ = reach.send(Stage::Cleared);
        };
        let thread = std::thread::Builder::new().spawn(keep)?;
        Ok(Self {
            give,
            held,
            stage,
            thread,
        })
    }

    fn keep(self, child: std::process::Child, tree: crate::platform::Tree) -> Process {
        let pid = child.id();
        let _ = self.give.send((child, tree));
        Process {
            pid,
            held: self.held,
            stage: self.stage,
            keeper: Some(self.thread),
        }
    }
}

impl Process {
    fn runs(&self) -> bool {
        *self.stage.borrow() == Stage::Running
    }

    fn signal(&self, how: fn(u32)) {
        let held = lock(&self.held);
        if *held && self.runs() {
            how(self.pid);
        }
    }

    fn give_up(&mut self) {
        self.keeper = None;
        eprintln!(
            "meta: T3 (process {}) or an agent it left did not end",
            self.pid
        );
    }

    async fn reached(&self, stage: Stage) {
        let mut reached = self.stage.clone();
        let _ = reached.wait_for(|now| *now >= stage).await;
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.signal(crate::platform::kill);
        let Some(keeper) = self.keeper.take() else {
            return;
        };
        let started = std::time::Instant::now();
        while !keeper.is_finished() {
            if started.elapsed() > CLEAR_LIMIT {
                return self.give_up();
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn stop_left_behind(binary: &Path, home: &Path) -> Option<u32> {
    let runtime = home.join("userdata").join("server-runtime.json");
    let written = std::fs::metadata(&runtime)
        .and_then(|meta| meta.modified())
        .ok();
    let pid = std::fs::read_to_string(&runtime)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|value| value["pid"].as_u64())
        .and_then(|pid| u32::try_from(pid).ok())?;
    let base = home.to_string_lossy().into_owned();
    let mut arguments = serve_args().to_vec();
    arguments.extend(["--base-dir", base.as_str()]);
    let runs_t3 = || crate::platform::runs(pid, binary, &arguments, written);
    if !runs_t3() {
        return None;
    }
    crate::platform::terminate(pid);
    for _ in 0..50 {
        if !runs_t3() {
            return Some(pid);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if runs_t3() {
        crate::platform::kill(pid);
    }
    Some(pid)
}

const START_ATTEMPTS: u32 = 3;

async fn wait_for_origin(runtime: &Path, process: &Process) -> Result<Option<String>, String> {
    for _ in 0..300 {
        if let Ok(text) = tokio::fs::read_to_string(runtime).await
            && let Some(origin) = listening_origin(&text, Some(process.pid))?
        {
            return Ok(Some(origin));
        }
        if !process.runs() {
            return Ok(None);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Err(format!(
        "T3 {} did not start listening within 30 s",
        t3_version()
    ))
}

pub(crate) fn listening_origin(text: &str, pid: Option<u32>) -> Result<Option<String>, String> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return Ok(None);
    };
    if value["pid"].as_u64() != pid.map(u64::from) {
        return Ok(None);
    }
    match value["serverVersion"].as_str() {
        Some(version) if version != t3_version() => Err(format!(
            "The t3 executable runs T3 {version}; Meta-Harness needs {}",
            t3_version()
        )),
        Some(_) => Ok(value["origin"].as_str().map(str::to_owned)),
        None => Ok(None),
    }
}
