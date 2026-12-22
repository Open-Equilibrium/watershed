use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use futures_util::future::BoxFuture;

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
    child: tokio::process::Child,
    tree: Option<crate::platform::Tree>,
    pub origin: String,
    home: PathBuf,
    binary: PathBuf,
}

impl Server {
    pub async fn start(binary: &Path, home: &Path) -> Result<Self, String> {
        let runtime = home.join("userdata").join("server-runtime.json");
        let (image, base) = (binary.to_owned(), home.to_owned());
        tokio::task::spawn_blocking(move || stop_left_behind(&image, &base))
            .await
            .map_err(|e| e.to_string())?;
        for attempt in 1..=START_ATTEMPTS {
            let _ = tokio::fs::remove_file(&runtime).await;
            let mut command = tokio::process::Command::new(binary);
            command
                .args(serve_args())
                .arg("--base-dir")
                .arg(home)
                .current_dir(home)
                .env("T3CODE_HOME", home)
                .envs(QUIET_ENV)
                .env_remove(crate::relay::THREAD)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true);
            #[cfg(unix)]
            command.process_group(0);
            let mut child = crate::spawn(&mut command)
                .map_err(|e| format!("Could not start T3 at {}: {e}", binary.display()))?;
            let tree = match child.id() {
                Some(pid) => match crate::platform::hold_tree(pid) {
                    Some(tree) => Some(tree),
                    None => {
                        let _ = child.kill().await;
                        return Err("Could not hold T3 and its agents in one job".to_owned());
                    }
                },
                None => None,
            };
            match wait_for_origin(&runtime, &mut child).await? {
                Some(origin) => {
                    return Ok(Self {
                        child,
                        tree,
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

    pub async fn stop(&mut self) {
        if let Some(pid) = self.child.id() {
            crate::platform::terminate(pid);
        }
        if tokio::time::timeout(Duration::from_secs(5), self.child.wait())
            .await
            .is_err()
        {
            if let Some(pid) = self.child.id() {
                crate::platform::kill(pid);
            }
            let _ = self.child.kill().await;
        }
        self.tree = None;
    }
}

fn stop_left_behind(binary: &Path, home: &Path) {
    let runtime = home.join("userdata").join("server-runtime.json");
    let written = std::fs::metadata(&runtime)
        .and_then(|meta| meta.modified())
        .ok();
    let Some(pid) = std::fs::read_to_string(&runtime)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|value| value["pid"].as_u64())
        .and_then(|pid| u32::try_from(pid).ok())
    else {
        return;
    };
    let base = home.to_string_lossy().into_owned();
    let mut arguments = serve_args().to_vec();
    arguments.extend(["--base-dir", base.as_str()]);
    let runs_t3 = || crate::platform::runs(pid, binary, &arguments, written);
    if !runs_t3() {
        return;
    }
    crate::platform::terminate(pid);
    for _ in 0..50 {
        if !runs_t3() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if runs_t3() {
        crate::platform::kill(pid);
    }
}

const START_ATTEMPTS: u32 = 3;

async fn wait_for_origin(
    runtime: &Path,
    child: &mut tokio::process::Child,
) -> Result<Option<String>, String> {
    let pid = child.id();
    for _ in 0..300 {
        if let Ok(text) = tokio::fs::read_to_string(runtime).await
            && let Some(origin) = listening_origin(&text, pid)?
        {
            return Ok(Some(origin));
        }
        if matches!(child.try_wait(), Ok(Some(_))) {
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
