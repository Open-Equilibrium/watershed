use std::io::IsTerminal;
use std::path::Path;

use meta_harness_core::{T3_THREAD, remote, running_t3};

const REFUSED: &str = "This command acts for a person, so it does not run inside an agent's \
     session or a thread's terminal. An agent uses its T3 Code tools, which keep to its \
     permissions; a person uses another terminal or Liquid.";

pub(crate) async fn person(home: &Path, require_terminal: bool) -> Result<remote::Host, String> {
    let thread = std::env::var_os(T3_THREAD);
    if thread.is_some_and(|thread| !thread.is_empty()) {
        return Err(REFUSED.to_owned());
    }
    if require_terminal && (!std::io::stdin().is_terminal() || !std::io::stdout().is_terminal()) {
        return Err("Configuration import requires an interactive terminal.".to_owned());
    }
    let host = match crate::connect(home).await {
        Ok(host) => host,
        Err(error) => {
            return Err(match running_t3(home) {
                Some(t3) if started_by(t3).await? => REFUSED.to_owned(),
                _ => error,
            });
        }
    };
    if started_by(host.status().await?.pid).await? {
        return Err(REFUSED.to_owned());
    }
    Ok(host)
}

#[cfg(unix)]
async fn started_by(ancestor: u32) -> Result<bool, String> {
    let parents = parents().await?;
    let mut process = std::process::id();
    let mut parent = *parents
        .get(&process)
        .ok_or("Could not read which program started this command.")?;
    for _ in 0..parents.len() {
        if parent == ancestor {
            return Ok(true);
        }
        match parents.get(&parent) {
            Some(next) if *next != process => (process, parent) = (parent, *next),
            _ => break,
        }
    }
    Ok(false)
}

#[cfg(windows)]
async fn started_by(_ancestor: u32) -> Result<bool, String> {
    Ok(false)
}

#[cfg(target_os = "linux")]
async fn parents() -> Result<std::collections::HashMap<u32, u32>, String> {
    let numbered = |name: std::ffi::OsString| name.to_str()?.parse::<u32>().ok();
    let parents = std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let pid = numbered(entry.file_name())?;
            let stat = std::fs::read(entry.path().join("stat")).ok()?;
            let named = stat.iter().rposition(|byte| *byte == b')')?;
            let after = String::from_utf8_lossy(&stat[named + 1..]).into_owned();
            Some((pid, after.split_whitespace().nth(1)?.parse().ok()?))
        });
    Ok(parents.collect())
}

#[cfg(all(unix, not(target_os = "linux")))]
async fn parents() -> Result<std::collections::HashMap<u32, u32>, String> {
    const LIMIT: std::time::Duration = std::time::Duration::from_secs(10);
    let mut list = std::process::Command::new("/bin/ps");
    list.args(["-axo", "pid=,ppid="]);
    let what = "Could not read which program started this command";
    let listed = meta_harness_core::asked(list, what, "", LIMIT, 16 * 1024 * 1024).await?;
    let parents = listed
        .stdout
        .lines()
        .filter_map(|line| {
            let mut numbers = line.split_whitespace();
            Some((numbers.next()?.parse().ok()?, numbers.next()?.parse().ok()?))
        })
        .collect();
    Ok(parents)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_process_knows_who_started_it() {
        let parent = std::os::unix::process::parent_id();
        assert_eq!(started_by(parent).await, Ok(true));
        assert_eq!(started_by(std::process::id()).await, Ok(false));
    }
}
