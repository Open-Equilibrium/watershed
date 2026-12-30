use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub(super) const HOME: &str = "T3CODE_HOME";
const STARTED: &str = "t3-process.json";
const STARTING: &str = "t3-starting";

fn home_variable(home: &Path) -> OsString {
    let mut variable = OsString::from(HOME);
    variable.push("=");
    variable.push(home);
    variable
}

pub(crate) fn runtime_file(home: &Path) -> PathBuf {
    home.join("userdata").join("server-runtime.json")
}

#[derive(Deserialize, Serialize)]
struct Started {
    pid: u32,
    started: String,
}

pub(crate) fn starting(home: &Path) -> Result<Stdio, String> {
    let held = home.join(STARTING);
    let failed =
        |e: std::io::Error| format!("Could not note T3's start in {}: {e}", home.display());
    std::fs::create_dir_all(home).map_err(failed)?;
    for old in [&home.join(STARTED), &held] {
        forget(old)?;
    }
    std::fs::File::create_new(&held).map_err(failed)?;
    match crate::platform::hold(&held).map_err(failed)? {
        Some(held) => Ok(held.into()),
        None => Err(failed(std::io::ErrorKind::ResourceBusy.into())),
    }
}

fn is_starting(home: &Path) -> Result<bool, String> {
    if runtime_file(home).exists() {
        return Ok(false);
    }
    let held = home.join(STARTING);
    match crate::platform::hold(&held) {
        Ok(free) => Ok(free.is_none()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!(
            "Could not find out whether T3 starts from {}: {e}.",
            held.display()
        )),
    }
}

pub(crate) fn note_started(home: &Path, pid: u32) -> Result<(), String> {
    let Some(process) = crate::platform::process(pid)? else {
        return Ok(());
    };
    let started = Started {
        pid,
        started: process.mark,
    };
    let text = serde_json::to_string(&started).map_err(|e| e.to_string())?;
    crate::store::write_private(&home.join(STARTED), &text)
}

pub(crate) fn running(home: &Path) -> Result<Option<String>, String> {
    let Some(known) = read_json::<Started>(&home.join(STARTED)) else {
        return Ok(None);
    };
    match runs(&known)? {
        true => serde_json::to_string(&known)
            .map(Some)
            .map_err(|e| e.to_string()),
        false => Ok(None),
    }
}

pub(crate) fn has_ended(instance: &str) -> Result<bool, String> {
    match serde_json::from_str(instance) {
        Ok(known) => runs(&known).map(|runs| !runs),
        Err(_) => Ok(false),
    }
}

fn runs(known: &Started) -> Result<bool, String> {
    let now = crate::platform::process(known.pid)?;
    Ok(now.is_some_and(|now| now.mark == known.started))
}

pub fn running_t3(home: &Path) -> Option<u32> {
    let known: Started = read_json(&home.join("t3").join(STARTED))?;
    runs(&known).ok()?.then_some(known.pid)
}

pub(crate) fn stop_left_behind(home: &Path) -> Result<(), String> {
    const LOOKS: u32 = 20;
    let record = home.join(STARTED);
    let known: Option<Started> = read_json(&record);
    let mut t3 = known.as_ref().map(|known| known.pid);
    if let Some(known) = &known {
        stop(known)?;
    }
    let ended = ends(LOOKS, || {
        if !is_served(home)? {
            return Ok(known.is_none() && is_starting(home)?);
        }
        if known.is_none()
            && let Some(published) = published(home)?
        {
            t3 = Some(published.pid);
            stop(&published)?;
        }
        Ok(true)
    })?;
    if !ended {
        let process = t3.map_or(String::new(), |pid| format!(" as process {pid}"));
        return Err(format!(
            "T3 still runs with {}{process}, and Meta-Harness could not end it, so nothing was \
             started. Try again in a moment, or end it first.",
            home.display()
        ));
    }
    end_agents(home, t3);
    forget(&record)
}

pub(super) fn end_agents(home: &Path, t3: Option<u32>) {
    crate::platform::end_leftovers(&home_variable(home), t3);
    #[cfg(target_os = "linux")]
    super::agent_slice::stop(home);
}

fn forget(file: &Path) -> Result<(), String> {
    match std::fs::remove_file(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("Could not remove {}: {e}", file.display()))
        }
        _ => Ok(()),
    }
}

fn read_json<T: serde::de::DeserializeOwned>(file: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Published {
    pid: u32,
    started_at: String,
}

fn published(home: &Path) -> Result<Option<Started>, String> {
    const CLOCKS_DIFFER: Duration = Duration::from_secs(2);
    let Some(Published { pid, started_at }) = read_json(&runtime_file(home)) else {
        return Ok(None);
    };
    let at = crate::util::rfc3339_millis(&started_at).and_then(|at| u64::try_from(at).ok());
    let (Some(at), Some(process)) = (at, crate::platform::process(pid)?) else {
        return Ok(None);
    };
    let image = crate::platform::image(pid)?;
    let is_t3 = image.is_some_and(|image| image.file_stem().is_some_and(|name| name == "t3"));
    let was_there = process.started <= UNIX_EPOCH + Duration::from_millis(at) + CLOCKS_DIFFER;
    Ok((is_t3 && was_there).then_some(Started {
        pid,
        started: process.mark,
    }))
}

fn stop(t3: &Started) -> Result<(), String> {
    let runs = || runs(t3);
    for stop in [crate::platform::terminate, crate::platform::kill] {
        if !runs()? {
            return Ok(());
        }
        stop(t3.pid);
        if ends(50, runs)? {
            return Ok(());
        }
    }
    Err(format!(
        "T3 still runs as process {} and does not end. End it, then try again.",
        t3.pid
    ))
}

pub(crate) fn ends(
    looks: u32,
    mut runs: impl FnMut() -> Result<bool, String>,
) -> Result<bool, String> {
    for look in 1..=looks {
        if !runs()? {
            return Ok(true);
        }
        if look < looks {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    Ok(false)
}

fn is_served(home: &Path) -> Result<bool, String> {
    use rusqlite::{Connection, ErrorCode, OpenFlags};
    let lock = home.join("userdata").join("server-owner.sqlite");
    if !lock.exists() {
        return Ok(false);
    }
    let read = || {
        let lock = Connection::open_with_flags(&lock, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        lock.busy_timeout(Duration::ZERO)?;
        lock.query_row("SELECT 1 FROM sqlite_schema", [], |_| Ok(()))
    };
    match read() {
        Ok(()) | Err(rusqlite::Error::QueryReturnedNoRows) => Ok(false),
        Err(e) if e.sqlite_error_code() == Some(ErrorCode::DatabaseBusy) => Ok(true),
        Err(e) => Err(format!(
            "Could not find out whether T3 runs from {}: {e}.",
            lock.display()
        )),
    }
}
