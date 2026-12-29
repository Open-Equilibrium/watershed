use std::path::{Component, Path, PathBuf};
use std::process::{Command, Output, Stdio};

use sha2::{Digest, Sha256};

pub(crate) fn name(home: &Path) -> String {
    let mut data = PathBuf::new();
    for part in home.join("userdata").components() {
        match part {
            Component::ParentDir => {
                data.pop();
            }
            part => data.push(part),
        }
    }
    let digest = crate::util::hex(&Sha256::digest(data.to_string_lossy().as_bytes()));
    format!("app-t3code-agents-{}.slice", &digest[..12])
}

pub(super) fn stop(home: &Path) {
    let slice = name(home);
    let state = systemctl(&["show", &slice, "--property=ActiveState", "--value"]);
    if !state.is_ok_and(|state| state.stdout.trim_ascii() == b"active") {
        return;
    }
    let failed = match systemctl(&["stop", &slice]) {
        Ok(stopped) if stopped.status.success() => return,
        Ok(stopped) => String::from_utf8_lossy(&stopped.stderr).trim().to_owned(),
        Err(error) => error.to_string(),
    };
    eprintln!("meta: Could not stop the agents T3 left in {slice}: {failed}");
}

fn systemctl(args: &[&str]) -> std::io::Result<Output> {
    const RUNTIME: &str = "XDG_RUNTIME_DIR";
    let mut command = Command::new("systemctl");
    command.arg("--user").args(args);
    if std::env::var_os(RUNTIME).is_none_or(|folder| folder.is_empty()) {
        let user = rustix::process::getuid().as_raw();
        command.env(RUNTIME, format!("/run/user/{user}"));
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::spawn_alone(|| command.spawn())?.wait_with_output()
}
