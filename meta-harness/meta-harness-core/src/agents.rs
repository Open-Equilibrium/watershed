use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::json;
use crate::database::{Database, failed};
use crate::store::{now_ms, sql};
use crate::{ModelChoice, Permissions};

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS liquid_agent (agent TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS left_thread (
    thread TEXT PRIMARY KEY, agent TEXT NOT NULL, title TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS agent_unreverted (agent TEXT PRIMARY KEY, changes TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS agent_profile (
    id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE, named INTEGER NOT NULL, root TEXT NOT NULL,
    model TEXT NOT NULL, permissions TEXT NOT NULL, request TEXT, thread TEXT NOT NULL,
    previous TEXT, generation INTEGER NOT NULL, seen_instructions TEXT NOT NULL,
    seen_routines TEXT NOT NULL, created_ms INTEGER NOT NULL, title TEXT,
    icon TEXT NOT NULL DEFAULT '', carried TEXT, set_id TEXT, sent TEXT, noticed TEXT);
CREATE TABLE IF NOT EXISTS agent_given_up (
    agent TEXT NOT NULL, job TEXT NOT NULL, sent TEXT NOT NULL, stated_ms INTEGER NOT NULL,
    state TEXT NOT NULL, PRIMARY KEY (agent, job));
CREATE TABLE IF NOT EXISTS agent_thread (
    agent TEXT NOT NULL, thread TEXT NOT NULL, generation INTEGER NOT NULL,
    PRIMARY KEY (agent, generation));
CREATE TABLE IF NOT EXISTS agent_change (
    id INTEGER PRIMARY KEY AUTOINCREMENT, agent TEXT NOT NULL, thread TEXT NOT NULL,
    turn INTEGER, kind TEXT NOT NULL, before TEXT, after TEXT, created_ms INTEGER NOT NULL,
    undone INTEGER NOT NULL DEFAULT 0, held INTEGER NOT NULL DEFAULT 0, outcome TEXT);
CREATE TABLE IF NOT EXISTS agent_mention (
    id INTEGER PRIMARY KEY AUTOINCREMENT, agent TEXT NOT NULL, source TEXT NOT NULL,
    thread TEXT NOT NULL, message TEXT NOT NULL, text TEXT NOT NULL,
    created_ms INTEGER NOT NULL);
";

const MAX_NAME_CHARS: usize = 40;
const MAX_ICON_BYTES: usize = 200;
pub(crate) const INSTRUCTIONS: &str = "instructions.md";
pub(crate) const ROUTINE_KEYS: [&str; 10] = [
    "id",
    "title",
    "prompt",
    "enabled",
    "schedule",
    "projectId",
    "workspaceStrategy",
    "modelSelection",
    "runtimeMode",
    "interactionMode",
];
pub(crate) const OPTIONAL_ROUTINE_KEYS: [&str; 2] = ["sendMode", "gateScript"];
const COMPARED_KEYS: [&str; 5] = ["id", "title", "prompt", "enabled", "schedule"];
const PERSON_WRITES: &str = "\n\nThe person writes:\n";

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct NewAgent {
    pub name: Option<String>,
    pub root: String,
    pub model: ModelChoice,
    pub permissions: Permissions,
    pub instructions: String,
    pub request: Option<String>,
    pub thread: Option<String>,
    pub set: crate::SetChoice,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    pub id: String,
    pub name: String,
    pub title: String,
    pub icon: String,
    pub named: bool,
    pub root: String,
    pub model: ModelChoice,
    pub permissions: Permissions,
    pub memory: PathBuf,
    pub request: Option<String>,
    pub thread: String,
    pub previous: Option<String>,
    pub generation: u64,
    pub next_run_ms: Option<u64>,
    pub threads: Vec<String>,
    pub set: Option<String>,
    pub elsewhere: Option<Elsewhere>,
}

impl Agent {
    pub(crate) fn places(&self) -> impl Iterator<Item = &String> {
        std::iter::once(&self.thread).chain(&self.previous)
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Elsewhere {
    pub host: String,
    pub job: String,
    pub standing: ElsewhereStanding,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElsewhereStanding {
    Silent,
    Unlinked,
    Unclear,
    Forgotten,
    Arrived,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct NewRoutine {
    pub id: Option<String>,
    pub title: String,
    pub prompt: String,
    pub schedule: crate::thread::Schedule,
    pub delivery: crate::Delivery,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct AddedRoutine {
    pub id: String,
    pub webhook: Option<crate::Secret>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RoutineStanding {
    Unchanged,
    Changed,
    Unproven,
    Removed,
    Moved,
    Unknown,
    Untraced,
    Unrecorded,
    Absent,
    Withdrawn,
    Kept,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentChangeKind {
    Name,
    Instructions,
    RoutineAdded,
    RoutineRemoved,
    RoutineChanged,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentChangeOutcome {
    Dismissed,
    Discarded,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct AgentChange {
    pub id: i64,
    pub thread: String,
    pub turn: Option<u64>,
    pub kind: AgentChangeKind,
    pub before: Option<String>,
    pub after: Option<String>,
    pub routine: Option<crate::Automation>,
    pub created_ms: u64,
    pub undone: bool,
    pub outcome: Option<AgentChangeOutcome>,
    pub held: bool,
    pub outside_liquid: bool,
    pub shown_in: String,
    pub applies: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ArrivedRoutine {
    pub routine: crate::Automation,
    pub prompt: String,
    pub model: Option<crate::ModelChoice>,
    pub permissions: Permissions,
    pub came: bool,
    pub starts: bool,
    pub proposed: bool,
    pub version: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ArrivedChoice {
    pub id: String,
    pub created_at: String,
    pub version: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Mention {
    pub agent: String,
    pub name: String,
    pub title: String,
    pub icon: String,
    pub thread: String,
    pub message: String,
    pub text: String,
    pub created_ms: u64,
    pub root: String,
    pub answered: bool,
    pub answer: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Snapshot {
    pub instructions: String,
    pub routines: Vec<Value>,
    pub fresh: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub(crate) struct Sent {
    #[serde(default)]
    pub job: String,
    #[serde(default)]
    pub fingerprint: String,
    pub handoff: String,
    #[serde(default)]
    pub carried: Vec<Value>,
    #[serde(default)]
    pub thread: String,
    #[serde(default)]
    pub environment: String,
    #[serde(default)]
    pub departed_as: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub waiting: Vec<i64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GivenUpState {
    Stated,
    Absent,
    Arrived,
    Paused,
}

#[derive(Debug, Clone)]
pub(crate) struct GivenUp {
    pub sent: Sent,
    pub state: GivenUpState,
}

pub const MAX_MEMORY_BYTES: u64 = 100 * 1024 * 1024;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct AgentCarry {
    pub name: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub icon: String,
    pub named: bool,
    pub model: ModelChoice,
    pub permissions: Permissions,
    pub files: Vec<CarriedFile>,
    pub routines: Vec<Value>,
    pub handoff: String,
    pub set: Option<crate::CarriedTools>,
    pub waiting: Vec<CarriedChange>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct CarriedChange {
    pub kind: AgentChangeKind,
    pub before: Option<String>,
    pub after: Option<String>,
    pub created_ms: u64,
    pub applies: bool,
}

pub(crate) type Found = (AgentChangeKind, Option<String>, Option<String>);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub(crate) struct Unreverted {
    pub change: Found,
    pub target: Option<String>,
    pub turn: Option<u64>,
    pub recorded: Option<i64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct CarriedFile {
    pub path: String,
    pub bytes: String,
}

pub(crate) fn free_name(db: &Connection, home: &Path, name: &str) -> Result<String, String> {
    if get(db, home, name)?.is_none() {
        return Ok(name.to_owned());
    }
    for number in 2..100 {
        let candidate = format!("{name}-{number}");
        if check_name(&candidate).is_ok() && get(db, home, &candidate)?.is_none() {
            return Ok(candidate);
        }
    }
    Err(format!("No free name like {name} is left on this host."))
}

pub(crate) fn memory_files(folder: &Path) -> Result<Vec<(String, PathBuf, u64)>, String> {
    let mut found = Vec::new();
    let mut pending = vec![(String::new(), folder.to_path_buf())];
    while let Some((prefix, dir)) = pending.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("Could not read {}: {error}", dir.display())),
        };
        for entry in entries {
            let entry = entry.map_err(|e| format!("Could not read {}: {e}", dir.display()))?;
            let kind = entry
                .file_type()
                .map_err(|e| format!("Could not read {}: {e}", entry.path().display()))?;
            let name = entry.file_name().into_string().map_err(|_| {
                format!(
                    "{} has a name that is not valid UTF-8, so a move cannot carry it.",
                    entry.path().display()
                )
            })?;
            let relative = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            if kind.is_dir() {
                pending.push((relative, entry.path()));
            } else if kind.is_file() {
                let size = entry
                    .metadata()
                    .map_err(|e| format!("Could not read {}: {e}", entry.path().display()))?
                    .len();
                found.push((relative, entry.path(), size));
            }
        }
    }
    found.sort();
    Ok(found)
}

pub(crate) fn too_large(bytes: u64) -> Option<String> {
    (bytes > MAX_MEMORY_BYTES).then(|| {
        format!(
            "The agent's memory folder holds {} MiB; a move carries at most {} MiB.",
            bytes.div_ceil(1024 * 1024),
            MAX_MEMORY_BYTES / (1024 * 1024)
        )
    })
}

fn root_of(folder: &Path) -> Result<PathBuf, String> {
    match std::fs::canonicalize(folder) {
        Ok(root) => Ok(root),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(folder.to_path_buf()),
        Err(error) => Err(format!("Could not read {}: {error}", folder.display())),
    }
}

pub(crate) fn read_within(root: &Path, path: &Path, carried: u64) -> Result<Vec<u8>, String> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(
        &mut options,
        (rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32,
    );
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(&mut options, 0x0020_0000);
    let file = options
        .open(path)
        .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    if !file.metadata().is_ok_and(|metadata| metadata.is_file()) {
        return Err(format!(
            "{} is no plain file, so a move cannot carry it.",
            path.display()
        ));
    }
    let opened =
        opened_path(&file).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    if !opened.starts_with(root) {
        return Err(format!(
            "{} lies outside the agent's memory folder, so a move cannot carry it.",
            path.display()
        ));
    }
    let mut bytes = Vec::new();
    file.take(MAX_MEMORY_BYTES.saturating_sub(carried) + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    match too_large(carried + bytes.len() as u64) {
        Some(reason) => Err(reason),
        None => Ok(bytes),
    }
}

#[cfg(target_os = "linux")]
fn opened_path(file: &std::fs::File) -> std::io::Result<PathBuf> {
    use std::os::fd::AsRawFd;
    std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

#[cfg(target_os = "macos")]
fn opened_path(file: &std::fs::File) -> std::io::Result<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let path = rustix::fs::getpath(file)?;
    Ok(PathBuf::from(std::ffi::OsStr::from_bytes(path.as_bytes())))
}

#[cfg(windows)]
fn opened_path(file: &std::fs::File) -> std::io::Result<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::GetFinalPathNameByHandleW;
    let mut wide = vec![0u16; 260];
    loop {
        let length = unsafe {
            GetFinalPathNameByHandleW(
                file.as_raw_handle(),
                wide.as_mut_ptr(),
                wide.len() as u32,
                0,
            )
        } as usize;
        if length == 0 {
            return Err(std::io::Error::last_os_error());
        }
        if length < wide.len() {
            wide.truncate(length);
            return Ok(PathBuf::from(std::ffi::OsString::from_wide(&wide)));
        }
        wide.resize(length + 1, 0);
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn opened_path(_file: &std::fs::File) -> std::io::Result<PathBuf> {
    Err(std::io::ErrorKind::Unsupported.into())
}

pub(crate) fn carried_files(folder: &Path) -> Result<Vec<CarriedFile>, String> {
    let root = root_of(folder)?;
    let mut carried = 0;
    let mut files = Vec::new();
    for (path, full, _) in memory_files(folder)? {
        let bytes = read_within(&root, &full, carried)?;
        carried += bytes.len() as u64;
        files.push(CarriedFile {
            path,
            bytes: URL_SAFE_NO_PAD.encode(&bytes),
        });
    }
    Ok(files)
}

pub(crate) fn retitle(files: &mut [CarriedFile], title: &str) {
    let carried = files.iter_mut().find(|file| file.path == INSTRUCTIONS);
    if let Some(file) = carried
        && let Ok(bytes) = URL_SAFE_NO_PAD.decode(&file.bytes)
        && let Ok(text) = String::from_utf8(bytes)
        && heading(&text).is_some_and(|heading| heading != title)
    {
        file.bytes = URL_SAFE_NO_PAD.encode(with_heading(&text, title));
    }
}

pub(crate) fn pack(agent: &Agent, routines: Vec<Value>) -> Result<AgentCarry, String> {
    let files = carried_files(&agent.memory)?;
    Ok(AgentCarry {
        name: agent.name.clone(),
        title: agent.title.clone(),
        icon: agent.icon.clone(),
        named: agent.named,
        model: agent.model.clone(),
        permissions: agent.permissions,
        files,
        routines: routines.iter().map(remembered_routine).collect(),
        handoff: String::new(),
        set: None,
        waiting: Vec::new(),
    })
}

pub(crate) fn unpack(
    folder: &Path,
    files: &[CarriedFile],
    unchanged: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let previous = folder.with_extension("replaced");
    if previous.exists() && !folder.exists() {
        std::fs::rename(&previous, folder)
            .map_err(|error| format!("Could not restore {}: {error}", folder.display()))?;
    }
    let staging = folder.with_extension("unpacking");
    let _ = std::fs::remove_dir_all(&staging);
    crate::store::create_private_dir(&staging)?;
    let placed =
        stage(&staging, files, MAX_MEMORY_BYTES).and_then(|()| swap(&staging, folder, unchanged));
    let _ = std::fs::remove_dir_all(&staging);
    placed
}

pub(crate) fn remove_memory(folder: &Path) -> Result<(), String> {
    let remove = |path: &Path| match std::fs::remove_dir_all(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("Could not remove {}: {error}", path.display()))
        }
        _ => Ok(()),
    };
    let (previous, staging) = (
        folder.with_extension("replaced"),
        folder.with_extension("unpacking"),
    );
    remove(&staging)?;
    for path in [folder, &previous] {
        if path.exists() {
            std::fs::rename(path, &staging)
                .map_err(|error| format!("Could not remove {}: {error}", path.display()))?;
            remove(&staging)?;
        }
    }
    let _ = folder.parent().map(std::fs::remove_dir);
    Ok(())
}

pub(crate) fn stage(staging: &Path, files: &[CarriedFile], limit: u64) -> Result<(), String> {
    let mut listed = std::collections::HashSet::new();
    let mut folders = std::collections::BTreeSet::new();
    let mut left = limit;
    for file in files {
        let relative = Path::new(&file.path);
        let plain = relative
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
            && !file.path.split('/').any(|part| matches!(part, "" | "."));
        let renamed = cfg!(windows) && file.path.contains(['\\', ':']);
        if !plain || renamed {
            return Err(format!(
                "A carried memory file has no plain path: {:?}",
                file.path
            ));
        }
        if !listed.insert(relative) {
            return Err(format!(
                "The carried memory file {} is listed twice.",
                file.path
            ));
        }
        let bytes = URL_SAFE_NO_PAD
            .decode(&file.bytes)
            .ok()
            .ok_or_else(|| format!("The carried memory file {} is not readable.", file.path))?;
        left = left
            .checked_sub(bytes.len() as u64)
            .ok_or("The carried memory files are larger than a move may carry.")?;
        let target = staging.join(relative);
        if let Some(parent) = target.parent() {
            crate::store::create_private_dir(parent)?;
        }
        folders.extend(
            target
                .ancestors()
                .skip(1)
                .take_while(|dir| dir.starts_with(staging))
                .map(Path::to_path_buf),
        );
        let mut out = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|e| format!("Could not write {}: {e}", target.display()))?;
        out.write_all(&bytes)
            .and_then(|()| out.sync_all())
            .map_err(|e| format!("Could not write {}: {e}", target.display()))?;
        crate::platform::owner_only(&target, false)?;
    }
    for folder in &folders {
        crate::platform::sync_dir(folder)
            .map_err(|e| format!("Could not write {}: {e}", folder.display()))?;
    }
    Ok(())
}

fn swap(
    staging: &Path,
    folder: &Path,
    unchanged: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let previous = folder.with_extension("replaced");
    let _ = std::fs::remove_dir_all(&previous);
    let moved = match std::fs::rename(folder, &previous) {
        Ok(()) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => return Err(format!("Could not replace {}: {error}", folder.display())),
    };
    let checked = if moved { unchanged(&previous) } else { Ok(()) };
    let placed = checked.and_then(|()| {
        std::fs::rename(staging, folder)
            .map_err(|error| format!("Could not write {}: {error}", folder.display()))
    });
    if let Err(error) = placed {
        if moved {
            let _ = std::fs::rename(&previous, folder);
        }
        return Err(error);
    }
    if let Err(error) = crate::platform::sync_folder(folder) {
        if moved
            && std::fs::rename(folder, staging).is_ok()
            && std::fs::rename(&previous, folder).is_err()
        {
            let _ = std::fs::rename(staging, folder);
        }
        return Err(format!("Could not write {}: {error}", folder.display()));
    }
    if moved {
        let _ = std::fs::remove_dir_all(&previous);
    }
    Ok(())
}

pub(crate) fn of_thread(
    db: &Connection,
    home: &Path,
    thread: &str,
) -> Result<Option<Agent>, String> {
    single(db, home, "thread = ?1", thread)
}

pub(crate) fn memory(home: &Path, id: &str) -> PathBuf {
    home.join("agents").join(id).join("memory")
}

pub(crate) fn instructions_file(agent: &Agent) -> PathBuf {
    agent.memory.join(INSTRUCTIONS)
}

pub(crate) fn instructions(agent: &Agent) -> Result<String, String> {
    instructions_in(&agent.memory)
}

pub(crate) fn instructions_in(memory: &Path) -> Result<String, String> {
    let path = memory.join(INSTRUCTIONS);
    match std::fs::read_to_string(&path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(format!("Could not read {}: {error}", path.display())),
    }
}

pub(crate) fn write_instructions(agent: &Agent, text: &str) -> Result<(), String> {
    crate::store::write_private(&instructions_file(agent), text)
}

pub(crate) fn check_name(name: &str) -> Result<(), String> {
    let mut chars = name.chars();
    let valid = chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && name.len() <= MAX_NAME_CHARS;
    if valid {
        Ok(())
    } else {
        Err(format!(
            "An agent's name has 1 to {MAX_NAME_CHARS} lowercase letters, digits or dashes and starts with a letter: {name:?}"
        ))
    }
}

pub(crate) fn check_title(title: &str) -> Result<(), String> {
    if !title.is_empty()
        && title.chars().count() <= MAX_NAME_CHARS
        && title == title.trim()
        && !title.chars().any(|c| c.is_control() || is_bidi_mark(c))
    {
        Ok(())
    } else {
        Err(format!(
            "An agent's name has 1 to {MAX_NAME_CHARS} characters, no control or bidirectional formatting characters and no spaces at either end: {title:?}"
        ))
    }
}

fn is_bidi_mark(character: char) -> bool {
    matches!(
        u32::from(character),
        0x061C | 0x200E..=0x200F | 0x202A..=0x202E | 0x2066..=0x2069
    )
}

pub(crate) fn heading(instructions: &str) -> Option<&str> {
    let name = instructions.lines().next()?.strip_prefix("# ")?.trim();
    check_title(name).ok().map(|()| name)
}

pub(crate) fn with_heading(instructions: &str, name: &str) -> String {
    let body = match instructions.split_once('\n') {
        Some((first, rest)) if first.starts_with("# ") => rest,
        None if instructions.starts_with("# ") => "",
        _ => instructions,
    };
    format!("# {name}\n{}", body)
}

pub(crate) fn create(
    db: &Connection,
    home: &Path,
    new: &NewAgent,
    thread: &str,
) -> Result<Agent, String> {
    let id = crate::t3::fresh_id("agent");
    let name = new.name.as_ref().unwrap_or(&id);
    check_name(name)?;
    if get(db, home, name)?.is_some() {
        return Err(format!("An agent named {name} already exists."));
    }
    let memory = memory(home, &id);
    crate::store::create_private_dir(&memory)?;
    let text = if new.name.is_some() {
        with_heading(&format!("\n{}\n", new.instructions.trim()), name)
    } else {
        new.instructions.trim().to_owned()
    };
    crate::store::write_private(&memory.join(INSTRUCTIONS), &text)?;
    insert(db, &id, new, thread, &text)?;
    get(db, home, &id)?.ok_or_else(|| format!("Agent {name} was not stored."))
}

pub(crate) fn insert(
    db: &Connection,
    id: &str,
    new: &NewAgent,
    thread: &str,
    seen: &str,
) -> Result<(), String> {
    db.run(
        "INSERT INTO agent_profile (id, name, named, root, model, permissions, request, thread,
         previous, generation, seen_instructions, seen_routines, created_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, 0, ?9, '[]', ?10)",
        params![
            id,
            new.name.as_deref().unwrap_or(id),
            new.name.is_some(),
            new.root,
            json(&new.model),
            json(&new.permissions),
            new.request,
            thread,
            seen,
            sql(now_ms())
        ],
    )?;
    db.run(
        "INSERT INTO agent_thread (agent, thread, generation) VALUES (?1, ?2, 0)",
        params![id, thread],
    )
}

const COLUMNS: &str =
    "id, name, named, root, model, permissions, request, thread, previous, generation, title, icon,
     set_id";

pub(crate) fn list(db: &Connection, home: &Path) -> Result<Vec<Agent>, String> {
    let sql = format!("SELECT {COLUMNS} FROM agent_profile ORDER BY name");
    db.all(&sql, [], |row| row_of(row, home))?
}

pub(crate) fn get(db: &Connection, home: &Path, key: &str) -> Result<Option<Agent>, String> {
    single(db, home, "id = ?1 OR name = ?1", key)
}

fn single(db: &Connection, home: &Path, filter: &str, key: &str) -> Result<Option<Agent>, String> {
    db.found(
        &format!("SELECT {COLUMNS} FROM agent_profile WHERE {filter}"),
        [key],
        |row| row_of(row, home),
    )?
    .transpose()
}

fn update(
    db: &Connection,
    id: &str,
    sql: &str,
    params: impl rusqlite::Params,
) -> Result<(), String> {
    let changed = db.changed(sql, params)?;
    found(changed, id)
}

pub(crate) fn advance(db: &Connection, id: &str, next: &str, previous: &str) -> Result<(), String> {
    let tx = db.unchecked_transaction().map_err(failed)?;
    update(
        &tx,
        id,
        "UPDATE agent_profile SET previous = ?3, thread = ?2, generation = generation + 1
         WHERE id = ?1",
        params![id, next, previous],
    )?;
    tx.run(
        "INSERT INTO agent_thread (agent, thread, generation)
         SELECT id, thread, generation FROM agent_profile WHERE id = ?1",
        [id],
    )?;
    tx.commit().map_err(failed)
}

pub(crate) fn replaced(db: &Connection, agent: &Agent) -> Result<Option<String>, String> {
    let mut threads = threads(db, &agent.id)?.into_iter();
    if threads.next().as_ref() != Some(&agent.thread) {
        return Err(format!(
            "The recorded threads of {} do not match its profile, so its routines stay as they are.",
            agent.title
        ));
    }
    Ok(threads.next())
}

pub(crate) fn settle(db: &Connection, id: &str) -> Result<(), String> {
    update(
        db,
        id,
        "UPDATE agent_profile SET previous = NULL WHERE id = ?1",
        [id],
    )
}

pub(crate) fn rename(db: &Connection, id: &str, title: &str) -> Result<(), String> {
    check_title(title)?;
    update(
        db,
        id,
        "UPDATE agent_profile SET title = ?2, named = 1 WHERE id = ?1",
        params![id, title],
    )
}

pub(crate) fn check_icon(icon: &str) -> Result<(), String> {
    if icon.len() > MAX_ICON_BYTES || icon.chars().any(char::is_control) {
        Err(format!(
            "An agent's icon takes up to {MAX_ICON_BYTES} bytes and no control characters."
        ))
    } else {
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Mark {
    Carried,
    Sent,
    Noticed,
}

impl Mark {
    fn column(self) -> &'static str {
        match self {
            Self::Carried => "carried",
            Self::Sent => "sent",
            Self::Noticed => "noticed",
        }
    }
}

pub(crate) fn mark_of(db: &Connection, id: &str, mark: Mark) -> Result<Option<String>, String> {
    let column = mark.column();
    let sql = format!("SELECT {column} FROM agent_profile WHERE id = ?1");
    db.one(&sql, [id], |row| row.get(0))
}

pub(crate) fn set_mark(
    db: &Connection,
    id: &str,
    mark: Mark,
    to: Option<&str>,
) -> Result<(), String> {
    let sql = format!(
        "UPDATE agent_profile SET {} = ?2 WHERE id = ?1",
        mark.column()
    );
    update(db, id, &sql, params![id, to])
}

pub(crate) fn note_sent(db: &Connection, id: &str, sent: &Sent) -> Result<(), String> {
    set_mark(db, id, Mark::Sent, Some(&json(sent)))
}

pub(crate) fn give_up(db: &mut Connection, id: &str, sent: &Sent) -> Result<(), String> {
    let tx = db.transaction().map_err(crate::database::failed)?;
    tx.run(
        "INSERT OR REPLACE INTO agent_given_up (agent, job, sent, stated_ms, state)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            id,
            sent.job,
            json(sent),
            sql(now_ms()),
            json(&GivenUpState::Stated)
        ],
    )?;
    set_mark(&tx, id, Mark::Sent, None)?;
    tx.commit().map_err(crate::database::failed)
}

pub(crate) fn given_up(db: &Connection, id: &str) -> Result<Vec<GivenUp>, String> {
    let sql = "SELECT sent, state FROM agent_given_up WHERE agent = ?1 ORDER BY stated_ms DESC";
    let rows: Vec<(String, String)> = db.all(sql, [id], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let given_up = rows.into_iter().map(|(sent, state)| {
        Ok(GivenUp {
            sent: serde_json::from_str(&sent).map_err(|e| e.to_string())?,
            state: serde_json::from_str(&state).map_err(|e| e.to_string())?,
        })
    });
    given_up.collect()
}

pub(crate) fn settle_given_up(
    db: &Connection,
    id: &str,
    job: &str,
    state: GivenUpState,
) -> Result<(), String> {
    db.run(
        "UPDATE agent_given_up SET state = ?3 WHERE agent = ?1 AND job = ?2",
        [id, job, &json(&state)],
    )
}

fn unresolved(db: &Connection, id: &str) -> Result<(), String> {
    let Some(mark) = mark_of(db, id, Mark::Sent)? else {
        return Ok(());
    };
    let carried = match sent_in(Some(&mark)) {
        Ok(sent) => sent
            .unwrap_or_default()
            .carried
            .into_iter()
            .map(Some)
            .collect(),
        Err(_) => vec![None],
    };
    for task in carried {
        db.run(
            "UPDATE routine SET state = 'untraced'
             WHERE origin = 'request' AND state IN ('here', 'waits', 'sent')
             AND (id = ?2 OR ?2 IS NULL AND agent = ?1)",
            params![id, task.as_ref().and_then(|task| task["id"].as_str())],
        )?;
    }
    Ok(())
}

pub(crate) fn sent(db: &Connection, id: &str) -> Result<Option<Sent>, String> {
    sent_in(mark_of(db, id, Mark::Sent)?.as_deref())
}

fn sent_in(mark: Option<&str>) -> Result<Option<Sent>, String> {
    mark.map(|sent| serde_json::from_str(sent).map_err(|e| e.to_string()))
        .transpose()
}

pub(crate) fn noticed(
    db: &Connection,
    id: &str,
    thread: &str,
) -> Result<Option<Option<u64>>, String> {
    let Some(noticed) = mark_of(db, id, Mark::Noticed)? else {
        return Ok(None);
    };
    let (at, turn): (String, Option<u64>) =
        serde_json::from_str(&noticed).map_err(|e| e.to_string())?;
    Ok((at == thread).then_some(turn))
}

pub(crate) fn note(
    db: &Connection,
    id: &str,
    thread: &str,
    turn: Option<u64>,
) -> Result<(), String> {
    set_mark(db, id, Mark::Noticed, Some(&json(&(thread, turn))))
}

pub(crate) fn set_icon(db: &Connection, id: &str, icon: &str) -> Result<(), String> {
    check_icon(icon)?;
    update(
        db,
        id,
        "UPDATE agent_profile SET icon = ?2 WHERE id = ?1",
        params![id, icon],
    )
}

pub(crate) fn set_tools(db: &Connection, id: &str, set: Option<&str>) -> Result<(), String> {
    update(
        db,
        id,
        "UPDATE agent_profile SET set_id = ?2 WHERE id = ?1",
        params![id, set],
    )
}

pub(crate) fn set_model(
    db: &Connection,
    id: &str,
    model: &ModelChoice,
    permissions: Permissions,
) -> Result<(), String> {
    update(
        db,
        id,
        "UPDATE agent_profile SET model = ?2, permissions = ?3 WHERE id = ?1",
        params![id, json(model), json(&permissions)],
    )
}

pub(crate) fn threads(db: &Connection, id: &str) -> Result<Vec<String>, String> {
    let sql = "SELECT thread FROM agent_thread WHERE agent = ?1 ORDER BY generation DESC";
    db.all(sql, [id], |row| row.get(0))
}

pub(crate) fn remove(db: &Connection, id: &str) -> Result<(), String> {
    let tx = db.unchecked_transaction().map_err(failed)?;
    tx.run("DELETE FROM agent_change WHERE agent = ?1", [id])?;
    unresolved(&tx, id)?;
    erase(&tx, id)?;
    tx.commit().map_err(failed)
}

fn erase(db: &Connection, id: &str) -> Result<(), String> {
    crate::arrival::remember(db, id)?;
    update(db, id, "DELETE FROM agent_profile WHERE id = ?1", [id])?;
    for table in [
        "liquid_agent",
        "agent_given_up",
        "agent_thread",
        "agent_mention",
        "agent_arrival",
        "agent_unreverted",
    ] {
        db.run(&format!("DELETE FROM {table} WHERE agent = ?1"), [id])?;
    }
    Ok(())
}

pub(crate) fn unreverted(db: &Connection, id: &str) -> Result<Vec<Unreverted>, String> {
    let sql = "SELECT changes FROM agent_unreverted WHERE agent = ?1";
    let saved: Option<String> = db.found(sql, [id], |row| row.get(0))?;
    saved.map_or(Ok(Vec::new()), |saved| {
        serde_json::from_str(&saved).map_err(|e| e.to_string())
    })
}

pub(crate) fn set_unreverted(
    db: &Connection,
    id: &str,
    unreverted: &[Unreverted],
) -> Result<(), String> {
    if unreverted.is_empty() {
        return db.run("DELETE FROM agent_unreverted WHERE agent = ?1", [id]);
    }
    db.run(
        "INSERT OR REPLACE INTO agent_unreverted (agent, changes) VALUES (?1, ?2)",
        params![id, json(&unreverted)],
    )
}

pub(crate) fn leave(
    db: &Connection,
    agent: &Agent,
    notices: &[i64],
    deleted: &[String],
) -> Result<(), String> {
    let Sent {
        waiting: brought,
        carried,
        ..
    } = sent(db, &agent.id)?.unwrap_or_default();
    let tx = db.unchecked_transaction().map_err(failed)?;
    tx.run(
        "INSERT OR REPLACE INTO left_thread (thread, agent, title)
         SELECT thread, agent, ?2 FROM agent_thread WHERE agent = ?1",
        [&agent.id, &agent.title],
    )?;
    tx.run(
        "DELETE FROM agent_change WHERE agent = ?1
         AND (id IN (SELECT value FROM json_each(?2))
              OR (held = 0 OR undone = 1) AND id NOT IN (SELECT value FROM json_each(?3)))",
        params![agent.id, json(&brought), json(&notices)],
    )?;
    crate::routines::moved(&tx, &carried)?;
    erase(&tx, &agent.id)?;
    for thread in deleted {
        forget_left(&tx, thread)?;
    }
    tx.commit().map_err(failed)
}

pub(crate) fn has_left(db: &Connection, id: &str) -> Result<bool, String> {
    let sql = "SELECT EXISTS (SELECT 1 FROM left_thread WHERE agent = ?1)";
    db.one(sql, [id], |row| row.get(0))
}

pub(crate) fn mark_threads(
    db: &Connection,
    listed: &mut [crate::HostThread],
) -> Result<(), String> {
    let mut known: std::collections::HashMap<_, _> = db.all(
        "SELECT t.thread, p.id, COALESCE(NULLIF(p.title, ''), p.name), t.thread = p.thread
         FROM agent_thread t JOIN agent_profile p ON p.id = t.agent
         UNION ALL SELECT thread, agent, title, 0 FROM left_thread
         WHERE thread NOT IN (SELECT thread FROM agent_thread)",
        [],
        |row| {
            let agent = crate::ThreadAgent {
                id: row.get(1)?,
                title: row.get(2)?,
                current: row.get(3)?,
            };
            Ok((row.get::<_, String>(0)?, agent))
        },
    )?;
    for crate::HostThread { thread, .. } in listed {
        thread.agent = known.remove(&thread.id);
    }
    Ok(())
}

pub(crate) fn forget_left(db: &Connection, thread: &str) -> Result<(), String> {
    db.run(
        "DELETE FROM agent_change WHERE thread = ?1
         AND agent IN (SELECT agent FROM left_thread WHERE thread = ?1)",
        [thread],
    )?;
    db.run("DELETE FROM left_thread WHERE thread = ?1", [thread])
}

pub(crate) fn seen(db: &Connection, id: &str) -> Result<Snapshot, String> {
    let (instructions, routines): (String, String) = db.one(
        "SELECT seen_instructions, seen_routines FROM agent_profile WHERE id = ?1",
        [id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let routines: Option<Vec<Value>> =
        serde_json::from_str(&routines).map_err(|e| e.to_string())?;
    Ok(Snapshot {
        instructions,
        fresh: routines.is_none(),
        routines: routines.unwrap_or_default(),
    })
}

pub(crate) fn set_seen(db: &Connection, id: &str, seen: &Snapshot) -> Result<(), String> {
    update(
        db,
        id,
        "UPDATE agent_profile SET seen_instructions = ?2, seen_routines = ?3 WHERE id = ?1",
        params![id, seen.instructions, json(&seen.routines)],
    )
}

pub(crate) fn adopted_routine(task: &Value, cap: Permissions) -> Value {
    let asked = task["runtimeMode"]
        .as_str()
        .and_then(Permissions::from_mode)
        .unwrap_or(Permissions::Supervised);
    let mut adopted = serde_json::json!({
        "title": task["title"].clone(),
        "prompt": task["prompt"].clone(),
        "enabled": task["enabled"].clone(),
        "schedule": task["schedule"].clone(),
        "modelSelection": task["modelSelection"].clone(),
        "runtimeMode": asked.min(cap).mode(),
        "interactionMode": task["interactionMode"].clone(),
        "workspaceStrategy": {"type": "root"},
    });
    copy_optional(task, &mut adopted);
    adopted["threadMode"] = match task["threadMode"].as_str() {
        Some("fresh_session") => "fresh_session",
        _ => "continue",
    }
    .into();
    if adopted.get("gateScript").is_some() && cap != Permissions::FullAccess {
        adopted["enabled"] = Value::Bool(false);
    }
    adopted
}

pub(crate) fn routine_identity(task: &Value) -> Option<(&str, &str)> {
    let id = task["id"]
        .as_str()
        .filter(|id| !id.is_empty() && id.trim() == *id)?;
    let created = task["createdAt"].as_str().filter(|stamp| {
        stamp.len() == 24 && stamp.ends_with('Z') && crate::util::rfc3339_millis(stamp).is_some()
    })?;
    Some((id, created))
}

pub(crate) fn observed_routine(task: &Value) -> Value {
    let mut copy = routine_copy(task);
    copy["createdAt"] = task["createdAt"].clone();
    copy
}

pub(crate) fn remembered_routine(task: &Value) -> Value {
    let mut copy = observed_routine(task);
    if let Some(mode) = task.get("threadMode") {
        copy["threadMode"] = mode.clone();
    }
    copy
}

pub(crate) fn routine_copy(task: &Value) -> Value {
    let mut copy = serde_json::json!({});
    for key in ROUTINE_KEYS {
        copy[key] = task[key].clone();
    }
    copy_optional(task, &mut copy);
    copy
}

fn copy_optional(task: &Value, copy: &mut Value) {
    for key in OPTIONAL_ROUTINE_KEYS {
        if let Some(value) = task.get(key) {
            copy[key] = value.clone();
        }
    }
}

fn compared(task: &Value) -> Vec<&Value> {
    COMPARED_KEYS.iter().map(|key| &task[*key]).collect()
}

pub(crate) fn can_return(task: &Value, now_ms: u64) -> bool {
    task["schedule"]["type"] != "webhook" && !expired(task, now_ms)
}

pub(crate) fn expired(task: &Value, now_ms: u64) -> bool {
    let run_at = task["schedule"]["runAt"].as_str();
    let run_at = run_at.and_then(crate::util::rfc3339_millis);
    task["enabled"] == true
        && task["schedule"]["type"] == "once"
        && run_at.is_none_or(|at| at <= sql(now_ms))
}

pub(crate) fn last_state(seen: &Snapshot, listed: Option<&Vec<Value>>) -> Vec<(Value, bool)> {
    let last = listed.unwrap_or(&seen.routines);
    let known = |task: &Value| {
        let same =
            |seen: &Value| same_routine(seen, task) && seen["threadMode"] == task["threadMode"];
        listed.is_some() && seen.routines.iter().any(same)
    };
    last.iter()
        .map(|task| {
            let pause = task["enabled"] == true && !known(task);
            let mut task = task.clone();
            if pause {
                task["enabled"] = Value::Bool(false);
            }
            (task, pause)
        })
        .collect()
}

pub(crate) fn same_routine(left: &Value, right: &Value) -> bool {
    ROUTINE_KEYS
        .into_iter()
        .chain(OPTIONAL_ROUTINE_KEYS)
        .chain(["createdAt"])
        .all(|key| left[key] == right[key])
}

pub(crate) fn routine_change(
    before: Option<&Value>,
    task: &Value,
) -> Option<(AgentChangeKind, Option<String>, Option<String>)> {
    use AgentChangeKind::*;
    Some(match before {
        None => (RoutineAdded, None, Some(task.to_string())),
        Some(old) if old["createdAt"] != task["createdAt"] => {
            (RoutineRemoved, Some(old.to_string()), None)
        }
        Some(old) if compared(old) != compared(task) => (
            RoutineChanged,
            Some(old.to_string()),
            Some(task.to_string()),
        ),
        Some(_) => return None,
    })
}

pub(crate) fn differences(
    seen: &Snapshot,
    now: &Snapshot,
) -> Vec<(AgentChangeKind, Option<String>, Option<String>)> {
    let mut found = Vec::new();
    if seen.fresh {
        return found;
    }
    let named = |text: &str| heading(text).map(str::to_owned);
    if named(&seen.instructions) != named(&now.instructions)
        && let Some(after) = named(&now.instructions)
    {
        found.push((
            AgentChangeKind::Name,
            named(&seen.instructions),
            Some(after),
        ));
    }
    if seen.instructions != now.instructions {
        found.push((
            AgentChangeKind::Instructions,
            Some(seen.instructions.clone()),
            Some(now.instructions.clone()),
        ));
    }
    for task in &now.routines {
        let before = seen.routines.iter().find(|t| t["id"] == task["id"]);
        found.extend(routine_change(before, task));
    }
    for task in &seen.routines {
        if !now.routines.iter().any(|t| t["id"] == task["id"]) {
            found.push((
                AgentChangeKind::RoutineRemoved,
                Some(task.to_string()),
                None,
            ));
        }
    }
    found
}

pub(crate) fn record(
    db: &Connection,
    id: &str,
    thread: &str,
    turn: Option<u64>,
    held: bool,
    (kind, before, after): (AgentChangeKind, Option<String>, Option<String>),
) -> Result<i64, String> {
    db.run(
        "INSERT INTO agent_change (agent, thread, turn, kind, before, after, created_ms, held)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            id,
            thread,
            turn.map(sql),
            json(&kind),
            before,
            after,
            sql(now_ms()),
            held
        ],
    )?;
    Ok(db.last_insert_rowid())
}

pub(crate) fn bring(
    db: &Connection,
    id: &str,
    thread: &str,
    change: CarriedChange,
) -> Result<(), String> {
    let found = (change.kind, change.before, change.after);
    let brought = record(db, id, thread, None, true, found)?;
    db.run(
        "UPDATE agent_change SET created_ms = ?2 WHERE id = ?1",
        params![brought, sql(change.created_ms)],
    )
}

pub(crate) fn recreated(
    db: &Connection,
    agent: &str,
    id: i64,
    saved: &Value,
) -> Result<(), String> {
    let field = match change(db, agent, id)?.kind {
        AgentChangeKind::RoutineRemoved => "before",
        AgentChangeKind::RoutineAdded => "after",
        _ => return Err("Only an addition or removal can recreate a routine.".into()),
    };
    update(
        db,
        agent,
        &format!("UPDATE agent_change SET {field} = ?2 WHERE id = ?1"),
        params![id, json(saved)],
    )?;
    let mut baseline = seen(db, agent)?;
    baseline.routines.retain(|task| task["id"] != saved["id"]);
    baseline.routines.push(saved.clone());
    set_seen(db, agent, &baseline)
}

pub(crate) fn changes(db: &Connection, id: &str) -> Result<Vec<AgentChange>, String> {
    let sql = "SELECT id, thread, turn, kind, before, after, created_ms, undone, held, outcome
               FROM agent_change WHERE agent = ?1 ORDER BY id";
    db.all(sql, [id], change_of)?
}

pub(crate) fn change(db: &Connection, id: &str, change: i64) -> Result<AgentChange, String> {
    db.found(
        "SELECT id, thread, turn, kind, before, after, created_ms, undone, held, outcome
         FROM agent_change WHERE agent = ?1 AND id = ?2",
        params![id, change],
        change_of,
    )?
    .ok_or_else(|| format!("The agent has no change {change}."))?
}

pub(crate) fn refresh(
    db: &Connection,
    change: i64,
    before: &Option<String>,
    after: &Option<String>,
) -> Result<(), String> {
    db.run(
        "UPDATE agent_change SET before = ?2, after = ?3 WHERE id = ?1",
        params![change, before, after],
    )
}

pub(crate) fn mark_applied(db: &Connection, change: i64) -> Result<(), String> {
    let sql = "UPDATE agent_change SET held = 0 WHERE id = ?1";
    update(db, &change.to_string(), sql, [change])
}

pub(crate) fn mark_undone(
    db: &Connection,
    change: i64,
    outcome: Option<AgentChangeOutcome>,
) -> Result<(), String> {
    let sql = "UPDATE agent_change SET undone = 1, outcome = ?2 WHERE id = ?1";
    let outcome = outcome.as_ref().map(json);
    update(db, &change.to_string(), sql, params![change, outcome])
}

pub(crate) fn add_mention(
    db: &Connection,
    agent: &Agent,
    source: &str,
    message: &str,
    text: &str,
) -> Result<(), String> {
    db.run(
        "INSERT INTO agent_mention (agent, source, thread, message, text, created_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![agent.id, source, agent.thread, message, text, sql(now_ms())],
    )
}

pub(crate) fn mentions(db: &Connection, source: &str) -> Result<Vec<Mention>, String> {
    db.all(
        "SELECT m.agent, p.name, COALESCE(NULLIF(p.title, ''), p.name), m.thread, m.message, m.created_ms, p.root, m.text,
                CASE WHEN p.named THEN p.icon ELSE '' END
         FROM agent_mention m JOIN agent_profile p ON p.id = m.agent
         WHERE m.source = ?1 ORDER BY m.id",
        [source],
        |row| {
            let created: i64 = row.get(5)?;
            Ok(Mention {
                agent: row.get(0)?,
                name: row.get(1)?,
                title: row.get(2)?,
                icon: row.get(8)?,
                thread: row.get(3)?,
                message: row.get(4)?,
                created_ms: u64::try_from(created).unwrap_or_default(),
                root: row.get(6)?,
                text: row.get(7)?,
                answered: false,
                answer: String::new(),
            })
        },
    )
}

pub(crate) fn opening(agent: &Agent, instructions: &str, handoff: Option<&str>) -> String {
    let memory = agent.memory.display();
    let file = instructions_file(agent);
    let file = file.display();
    let mut text = if agent.named {
        format!(
            "You are {name}, a persistent agent. Your instructions are in {file}; \
             its first line, `# {name}`, is your name. They read now:\n{instructions}",
            name = agent.title,
        )
    } else {
        format!(
            "You are a new persistent agent without a name yet. Choose a short name for the job \
             below, up to {MAX_NAME_CHARS} characters, and write your instructions to {file}, \
             starting with the line `# <name>`."
        )
    };
    text.push_str(&format!(
        "\n\nYour memory folder is {memory}. Read your instructions and notes there whenever you \
         wake up, and write down there whatever you need to remember next time: when this \
         conversation grows long, a fresh one replaces it. When the person asks you to work \
         differently, change {INSTRUCTIONS}. For recurring or scheduled work, use your \
         schedule_task tool, which binds the routine to this thread. Change your instructions, \
         name or routines only when the person asks in this conversation: what you change \
         while a routine woke you is undone and waits for the person's approval, so say what \
         you would change and why."
    ));
    if let Some(handoff) = handoff {
        text.push_str("\n\n");
        text.push_str(handoff);
    } else if let Some(request) = &agent.request
        && (agent.generation == 0 || !agent.named)
    {
        text.push_str(PERSON_WRITES);
        text.push_str(request);
    }
    text
}

pub(crate) fn spoken(opening: &str) -> Option<&str> {
    opening.split_once(PERSON_WRITES).map(|(_, said)| said)
}

pub(crate) fn full(context: Option<crate::Context>) -> bool {
    context.is_some_and(|context| {
        context.window > 0
            && context
                .tokens
                .is_some_and(|tokens| tokens.saturating_mul(5) >= context.window.saturating_mul(4))
    })
}

pub fn message_id(id: &str, generation: u64) -> String {
    format!("{id}-{generation}")
}

pub(crate) fn opening_generation(message: &str) -> Option<u64> {
    let (id, generation) = message.strip_prefix("agent-")?.rsplit_once('-')?;
    (id.len() == 24 && id.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| generation.parse().ok())
        .flatten()
}

fn found(changed: usize, id: &str) -> Result<(), String> {
    if changed == 0 {
        Err(format!("No agent is named {id}."))
    } else {
        Ok(())
    }
}

fn change_of(row: &rusqlite::Row<'_>) -> rusqlite::Result<Result<AgentChange, String>> {
    let kind: String = row.get(3)?;
    let before: Option<String> = row.get(4)?;
    let after: Option<String> = row.get(5)?;
    let created: i64 = row.get(6)?;
    let undone: bool = row.get(7)?;
    let held: bool = row.get(8)?;
    let outcome: Option<String> = row.get(9)?;
    let id: i64 = row.get(0)?;
    let thread: String = row.get(1)?;
    let turn: Option<i64> = row.get(2)?;
    Ok((|| {
        let kind: AgentChangeKind = serde_json::from_str(&kind).map_err(|e| e.to_string())?;
        let routine = match kind {
            AgentChangeKind::RoutineAdded | AgentChangeKind::RoutineChanged => after.as_deref(),
            AgentChangeKind::RoutineRemoved => before.as_deref(),
            AgentChangeKind::Name | AgentChangeKind::Instructions => None,
        }
        .and_then(|task| serde_json::from_str::<Value>(task).ok())
        .and_then(|task| crate::thread::routine(&task));
        Ok(AgentChange {
            id,
            shown_in: thread.clone(),
            thread,
            turn: turn.and_then(|turn| u64::try_from(turn).ok()),
            kind,
            before,
            after,
            routine,
            created_ms: u64::try_from(created).unwrap_or_default(),
            undone,
            outcome: outcome.and_then(|outcome| serde_json::from_str(&outcome).ok()),
            held,
            outside_liquid: false,
            applies: false,
        })
    })())
}

fn row_of(row: &rusqlite::Row<'_>, home: &Path) -> rusqlite::Result<Result<Agent, String>> {
    let id: String = row.get(0)?;
    let model: String = row.get(4)?;
    let permissions: String = row.get(5)?;
    let generation: i64 = row.get(9)?;
    Ok((|| {
        let name: String = row.get(1).map_err(failed)?;
        let title: Option<String> = row.get(10).map_err(failed)?;
        Ok(Agent {
            memory: memory(home, &id),
            title: title
                .filter(|title| !title.is_empty())
                .unwrap_or_else(|| name.clone()),
            icon: row.get(11).map_err(failed)?,
            name,
            named: row.get(2).map_err(failed)?,
            root: row.get(3).map_err(failed)?,
            model: serde_json::from_str(&model).map_err(|e| e.to_string())?,
            permissions: serde_json::from_str(&permissions).map_err(|e| e.to_string())?,
            request: row.get(6).map_err(failed)?,
            thread: row.get(7).map_err(failed)?,
            previous: row.get(8).map_err(failed)?,
            generation: u64::try_from(generation).map_err(|e| e.to_string())?,
            next_run_ms: None,
            threads: Vec::new(),
            set: row.get(12).map_err(failed)?,
            elsewhere: None,
            id,
        })
    })())
}
