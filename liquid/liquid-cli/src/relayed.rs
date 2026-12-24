use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use liquid_channel::{Failure, LONGEST_ANSWER};
use serde_json::Value;

use crate::protocol::{Connection, failed};

const DEVICE_THREADS: &str = "device-threads.json";
const MOST_STATE: u64 = 64 * 1024;
const PART: usize = 4 * 1024;
const SILENCE: Duration = Duration::from_secs(40);
const AWAY: &str = "Liquid on the device that started this thread cannot be reached. Nothing was \
     changed; try again when Liquid is open there.";
const BUSY: &str = "The device that started this thread answers too many calls at once. Nothing \
     was changed; try again.";
const NO_ACCESS: &str = "This thread has no access to the Workspace, or it ended. Only the \
     person can give it.";
const UNKNOWN: &str = "Meta-Harness does not run, so liq cannot tell whose Workspace this thread \
     works in. Nothing was changed; try again when it runs.";
const UNANSWERED: &str = "The device that keeps the Workspace gave no answer. A change may have \
     been made or not: read the current state before you try again.";

pub(super) fn open(thread: &str) -> Result<Option<Connection>, Failure> {
    let file = home()?.join(DEVICE_THREADS);
    let unreadable = |error: &dyn std::fmt::Display| {
        failed(format!("Could not read {}: {error}", file.display()))
    };
    let text = match std::fs::read(&file) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(unreadable(&error)),
    };
    let kept: Value = serde_json::from_slice(&text).map_err(|error| unreadable(&error))?;
    let (Some(meta), Some(threads)) = (kept["meta"].as_str(), kept["threads"].as_object()) else {
        return Err(unreadable(&"it is damaged"));
    };
    let here = |calls: &Value| calls == "here" || calls == "freed";
    let tied = match threads.get(thread) {
        Some(calls) if here(calls) => return Ok(None),
        Some(calls) if calls.get("device").is_some() => true,
        Some(_) => return Err(no_access()),
        None if kept["linked"] != true && threads.values().all(here) => return Ok(None),
        None => false,
    };
    called(Path::new(meta), thread, tied, SILENCE)
}

fn home() -> Result<PathBuf, Failure> {
    match std::env::var_os("META_HARNESS_HOME") {
        Some(home) if Path::new(&home).is_absolute() => Ok(home.into()),
        Some(_) => Err(failed("META_HARNESS_HOME must be an absolute path.")),
        None => std::env::home_dir()
            .map(|home| home.join(".meta-harness"))
            .ok_or_else(|| failed("The home folder is unknown; set META_HARNESS_HOME.")),
    }
}

fn called(
    meta: &Path,
    thread: &str,
    tied: bool,
    silence: Duration,
) -> Result<Option<Connection>, Failure> {
    let unusable = |reason: &dyn std::fmt::Display| {
        failed(format!("Could not use {}: {reason}.", meta.display()))
    };
    let mut child = Command::new(meta)
        .args(["device-call", thread])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| unusable(&error))?;
    let (input, output) = (child.stdin.take(), child.stdout.take());
    let (moved, moves) = channel();
    let ends = Ends(Some(std::thread::spawn(move || {
        watch(child, &moves, silence)
    })));
    let (Some(input), Some(output)) = (input, output) else {
        return Err(unusable(&"it has no input or output"));
    };
    let mut connection = Connection {
        writer: Box::new(Moving(input, moved.clone())),
        reader: Box::new(BufReader::new(Moving(output, moved))),
        unanswered: || Failure::new("unanswered", UNANSWERED),
        patience: LONGEST_ANSWER,
        unheard: false,
        _ends: Some(ends),
    };
    let mut line = String::new();
    let read = (&mut connection.reader)
        .take(MOST_STATE)
        .read_line(&mut line);
    read.map_err(|error| unusable(&error))?;
    if !line.ends_with('\n') {
        return Err(unusable(&"it gave no answer"));
    }
    let state: Value = serde_json::from_str(&line).unwrap_or_default();
    match state["state"].as_str() {
        Some("open") => Ok(Some(connection)),
        Some("not_passed") if !tied => Ok(None),
        Some("refused") => Err(no_access()),
        Some("unreachable") if !tied => Err(failed(UNKNOWN)),
        Some("away" | "unreachable") => Err(Failure::new("not_running", AWAY)),
        Some("busy") => Err(Failure::new("busy", BUSY)),
        Some("failed") => Err(failed(state["error"].as_str().unwrap_or_default())),
        _ => Err(unusable(&"it gave no answer")),
    }
}

fn no_access() -> Failure {
    Failure::new("no_access", NO_ACCESS)
}

fn watch(mut child: Child, moves: &Receiver<()>, silence: Duration) {
    while moves.recv_timeout(silence).is_ok() {}
    let _ = child.kill();
    let _ = child.wait();
}

pub(super) struct Ends(Option<JoinHandle<()>>);

impl Drop for Ends {
    fn drop(&mut self) {
        if let Some(watching) = self.0.take() {
            let _ = watching.join();
        }
    }
}

struct Moving<T>(T, Sender<()>);

impl Read for Moving<ChildStdout> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let read = self.0.read(into)?;
        let _ = self.1.send(());
        Ok(read)
    }
}

impl Write for Moving<ChildStdin> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let written = self.0.write(&bytes[..bytes.len().min(PART)])?;
        let _ = self.1.send(());
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;
    use std::time::Instant;

    use super::*;

    fn program(name: &str, script: &str) -> std::io::Result<(PathBuf, PathBuf)> {
        let home = std::env::temp_dir().join(format!("liq-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&home)?;
        let meta = home.join("meta");
        std::fs::write(&meta, script)?;
        std::fs::set_permissions(&meta, std::fs::Permissions::from_mode(0o755))?;
        Ok((home, meta))
    }

    #[test]
    fn a_meta_that_passes_a_long_request_on_slowly_is_not_silent() {
        let slowly = concat!(
            "#!/bin/sh\necho '{\"state\":\"open\"}'\nat=0\n",
            "while [ $at -lt 24 ]; do dd bs=4096 count=1 of=/dev/null 2> /dev/null\n",
            "sleep 0.1; at=$((at + 1)); done\nexec cat > /dev/null\n",
        );
        let (home, meta) = program("slow", slowly).unwrap();
        let opened = called(&meta, "thread", true, Duration::from_millis(700));
        let mut open = opened.unwrap().unwrap();
        let started = Instant::now();
        let long = vec![b'x'; 192 * 1024];
        assert!(open.writer.write_all(&long).is_ok());
        assert!(started.elapsed() > Duration::from_secs(1));
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_meta_that_falls_silent_is_ended_and_leaves_no_process() {
        let home = std::env::temp_dir().join(format!("liq-silent-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let (meta, pid) = (home.join("meta"), home.join("pid"));
        let silent = Duration::from_secs(2);
        for (said, code) in [
            ("", Err("failed")),
            ("echo '{\"state\":\"open\"}'\n", Ok("unanswered")),
        ] {
            let script = format!(
                "#!/bin/sh\necho $$ > '{}'\n{said}exec sleep 60\n",
                pid.display()
            );
            std::fs::write(&meta, script).unwrap();
            std::fs::set_permissions(&meta, std::fs::Permissions::from_mode(0o755)).unwrap();
            let started = Instant::now();
            let opened = called(&meta, "thread", true, silent);
            let ended = opened.map(|open| {
                let mut open = open.unwrap();
                let too_much = vec![b'x'; 1024 * 1024];
                assert!(open.writer.write_all(&too_much).is_err());
                open.answer().unwrap_err().code
            });
            assert_eq!(ended.as_deref().map_err(|error| error.code.as_str()), code);
            assert!(started.elapsed() < Duration::from_secs(20));
            let pid = std::fs::read_to_string(&pid).unwrap();
            let alive = Command::new("kill").args(["-0", pid.trim()]).output();
            assert!(!alive.unwrap().status.success(), "meta still runs");
        }
        std::fs::remove_dir_all(&home).unwrap();
    }
}
