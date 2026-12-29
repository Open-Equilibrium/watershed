use std::path::Path;

use meta_harness_core::{relay, remote, running_t3};

const REFUSED: &str = "This command acts for a person, so it does not run inside an agent's \
     session or a thread's terminal. An agent uses its T3 Code tools, which keep to its \
     permissions; a person uses another terminal or Liquid.";

pub(crate) async fn person(home: &Path) -> Result<remote::Host, String> {
    let thread = std::env::var_os(relay::THREAD);
    if thread.is_some_and(|thread| !thread.is_empty()) {
        return Err(REFUSED.to_owned());
    }
    let host = match crate::connect(home).await {
        Err(_) if running_t3(home).map_or(Ok(false), started_by)? => {
            return Err(REFUSED.to_owned());
        }
        connected => connected?,
    };
    if started_by(host.status().await?.pid)? {
        return Err(REFUSED.to_owned());
    }
    Ok(host)
}

#[cfg(unix)]
fn started_by(ancestor: u32) -> Result<bool, String> {
    let parents = parents();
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
fn started_by(_ancestor: u32) -> Result<bool, String> {
    Ok(false)
}

#[cfg(target_os = "linux")]
fn parents() -> std::collections::HashMap<u32, u32> {
    let numbered = |name: std::ffi::OsString| name.to_str()?.parse::<u32>().ok();
    std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let pid = numbered(entry.file_name())?;
            let stat = std::fs::read(entry.path().join("stat")).ok()?;
            let named = stat.iter().rposition(|byte| *byte == b')')?;
            let after = String::from_utf8_lossy(&stat[named + 1..]).into_owned();
            Some((pid, after.split_whitespace().nth(1)?.parse().ok()?))
        })
        .collect()
}

#[cfg(all(unix, not(target_os = "linux")))]
fn parents() -> std::collections::HashMap<u32, u32> {
    let listed = std::process::Command::new("/bin/ps")
        .args(["-axo", "pid=,ppid="])
        .output();
    String::from_utf8_lossy(&listed.map(|out| out.stdout).unwrap_or_default())
        .lines()
        .filter_map(|line| {
            let mut numbers = line.split_whitespace();
            Some((numbers.next()?.parse().ok()?, numbers.next()?.parse().ok()?))
        })
        .collect()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_process_knows_who_started_it() {
        assert_eq!(started_by(std::os::unix::process::parent_id()), Ok(true));
        assert_eq!(started_by(std::process::id()), Ok(false));
    }
}
