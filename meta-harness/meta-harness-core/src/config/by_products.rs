use std::path::{Path, PathBuf};

use serde_json::Value;

use super::instance_homes::Harness;

const CLAUDE_FILES: [&str; 10] = [
    ".last-cleanup",
    ".last-update-result.json",
    ".update.lock",
    "history.jsonl",
    "mcp-needs-auth-cache.json",
    "policy-limits.json",
    "policy-limits.json.stamp.json",
    "remote-settings-consent.json",
    "remote-settings.json",
    "stats-cache.json",
];

const CLAUDE_FOLDERS: [&str; 12] = [
    "cache",
    "child-logs",
    "debug",
    "image-cache",
    "logs",
    "paste-cache",
    "session-env",
    "sessions",
    "shell-snapshots",
    "statsig",
    "telemetry",
    "usage-data",
];

const CLAUDE_STORE: &str = "plugins/store";

const CLAUDE_STATE: &str = ".claude.json";

const CODEX_FILES: [&str; 12] = [
    ".codex-nfs-migration.lock",
    ".sandbox_migration",
    ".sqlite-maintenance.lock",
    "cloud-config-bundle-cache.json",
    "external_agent_session_imports.json",
    "history.jsonl",
    "installation_id",
    "mention_usage.json",
    "models_cache.json",
    "session_index.jsonl",
    "session_index.jsonl.lock",
    "version.json",
];

const CODEX_FOLDERS: [&str; 18] = [
    ".sandbox",
    ".sandbox-bin",
    ".tmp",
    "app-server-control",
    "app-server-daemon",
    "attachments",
    "cache",
    "db-backups",
    "ipc",
    "log",
    "mcp-oauth-locks",
    "memories",
    "memories_extensions",
    "memories_v2",
    "project-metadata-locks",
    "shell_snapshots",
    "skills/.system",
    "tmp",
];

const CODEX_DATABASES: [&str; 9] = [
    "agent_message_board",
    "goals",
    "logs",
    "memories",
    "message_board_evidence_records",
    "queue",
    "state",
    "thread_history",
    "turn_metadata",
];

pub(super) fn remove_by_products(harness: Harness, home: &Path) {
    let (files, folders): (&[&str], &[&str]) = match harness {
        Harness::Claude => (&CLAUDE_FILES, &CLAUDE_FOLDERS),
        Harness::Codex => (&CODEX_FILES, &CODEX_FOLDERS),
    };
    for folder in folders.iter().filter_map(|name| folder_in(home, name)) {
        let _ = std::fs::remove_dir_all(folder);
    }
    let mut found: Vec<PathBuf> = files.iter().map(|name| home.join(name)).collect();
    match harness {
        Harness::Claude => {
            found.extend(files_in(home, CLAUDE_STORE, claude_builtin));
            let mut states = files_in(home, "", claude_state);
            states.extend(files_in(home, "backups", claude_state));
            if !states.iter().any(|state| holds_more_than_state(state)) {
                found.extend(states);
            }
        }
        Harness::Codex => found.extend(files_in(home, "", codex_database)),
    }
    for file in found.iter().filter(|file| is_file(file)) {
        let _ = std::fs::remove_file(file);
    }
    if let Some(store) = folder_in(home, CLAUDE_STORE) {
        let _ = std::fs::remove_dir(store);
    }
}

fn folder_in(home: &Path, name: &str) -> Option<PathBuf> {
    let mut path = home.to_path_buf();
    for part in name.split('/').filter(|part| !part.is_empty()) {
        path.push(part);
        if !std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_dir()) {
            return None;
        }
    }
    Some(path)
}

fn is_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file())
}

fn files_in(home: &Path, folder: &str, known: fn(&str) -> bool) -> Vec<PathBuf> {
    let folder = folder_in(home, folder).and_then(|folder| std::fs::read_dir(folder).ok());
    folder
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| known(&entry.file_name().to_string_lossy()))
        .map(|entry| entry.path())
        .filter(|path| is_file(path))
        .collect()
}

fn claude_state(name: &str) -> bool {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    match name.strip_prefix(CLAUDE_STATE) {
        None => false,
        Some("" | ".backup") => true,
        Some(rest) => rest.strip_prefix(".backup.").is_some_and(digits),
    }
}

fn holds_more_than_state(file: &Path) -> bool {
    let read = std::fs::read(file).ok();
    let state = read.and_then(|text| serde_json::from_slice::<Value>(&text).ok());
    !state.is_some_and(|state| state.is_object() && !holds_a_login_or_server(&state))
}

fn holds_a_login_or_server(value: &Value) -> bool {
    match value {
        Value::Array(values) => values.iter().any(holds_a_login_or_server),
        Value::Object(entries) => entries.iter().any(|(name, value)| match value {
            Value::String(text) => !text.is_empty() && names_a_secret(name),
            Value::Object(servers) if name == "mcpServers" => !servers.is_empty(),
            value => holds_a_login_or_server(value),
        }),
        _ => false,
    }
}

fn names_a_secret(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["apikey", "credential", "password", "secret", "token"]
        .iter()
        .any(|secret| name.contains(secret))
}

fn claude_builtin(name: &str) -> bool {
    let hex = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_hexdigit());
    let Some((_, rest)) = name
        .strip_prefix("cc-plugin-")
        .and_then(|name| name.rsplit_once("_builtin-"))
    else {
        return false;
    };
    match rest.split_once(".json") {
        Some((hash, "")) => hex(hash),
        Some((hash, left)) => hex(hash) && left.strip_prefix(".tmp.").is_some_and(hex),
        None => false,
    }
}

fn codex_database(name: &str) -> bool {
    let Some((database, kind)) = name.split_once(".sqlite") else {
        return false;
    };
    let version = database.rsplit_once('_');
    ["", "-wal", "-shm", "-journal"].contains(&kind)
        && version.is_some_and(|(name, version)| {
            CODEX_DATABASES.contains(&name) && version.parse::<u32>().is_ok()
        })
}
