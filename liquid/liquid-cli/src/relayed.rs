use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use liquid_channel::Failure;
use serde_json::Value;

use crate::protocol::{Connection, failed};

const MOST_STATE: u64 = 64 * 1024;
const AWAY: &str = "Liquid on the device that started this thread cannot be reached. Nothing was \
     changed; try again when Liquid is open there.";
const BUSY: &str = "The device that started this thread answers too many calls at once. Nothing \
     was changed; try again.";
const UNANSWERED: &str = "The device that keeps the Workspace gave no answer. A change may have \
     been made or not: read the current state before you try again.";

pub(super) fn open(thread: &str) -> Result<Option<Connection>, Failure> {
    let Some(meta) = beside_this_program() else {
        return Ok(None);
    };
    let mut child = Command::new(&meta)
        .args(["device-call", thread])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| unusable(&meta, &error.to_string()))?;
    let (Some(writer), Some(reader)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(unusable(&meta, "it has no input or output"));
    };
    let mut reader = BufReader::new(reader);
    let mut line = String::new();
    let read = reader.by_ref().take(MOST_STATE).read_line(&mut line);
    read.map_err(|error| unusable(&meta, &error.to_string()))?;
    let state: Value = serde_json::from_str(&line).unwrap_or_default();
    match state["state"].as_str() {
        Some("open") => Ok(Some(Connection {
            writer: Box::new(writer),
            reader: Box::new(reader),
            unanswered: || Failure::new("unanswered", UNANSWERED),
        })),
        Some("not_passed") => Ok(None),
        Some("away") => Err(Failure::new("not_running", AWAY)),
        Some("busy") => Err(Failure::new("busy", BUSY)),
        Some("failed") => Err(failed(state["error"].as_str().unwrap_or_default())),
        _ => Err(unusable(&meta, "it gave no answer")),
    }
}

fn beside_this_program() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?.canonicalize().ok()?;
    let meta = program.with_file_name(format!("meta{}", std::env::consts::EXE_SUFFIX));
    meta.is_file().then_some(meta)
}

fn unusable(meta: &Path, reason: &str) -> Failure {
    failed(format!("Could not use {}: {reason}.", meta.display()))
}
