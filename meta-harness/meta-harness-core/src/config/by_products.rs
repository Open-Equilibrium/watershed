use std::path::Path;

use super::homes::{is_link, remove_link};
use super::instance_homes::Harness;

const CLAUDE: [&str; 36] = [
    ".last-cleanup",
    ".last-update-result.json",
    ".update.lock",
    "backups",
    "cache",
    "child-logs",
    "daemon",
    "daemon.json",
    "daemon.log",
    "debug",
    "dev-mods",
    "feedback",
    "feedback-bundles",
    "history.jsonl",
    "ide",
    "image-cache",
    "jobs",
    "logs",
    "mcp-needs-auth-cache.json",
    "paste-cache",
    "plugins",
    "policy-limits.json",
    "policy-limits.stamp.json",
    "remote-settings-consent.json",
    "remote-settings.json",
    "seed-admin",
    "session-env",
    "sessions",
    "shell-snapshots",
    "startup-perf",
    "state",
    "stats-cache.json",
    "statsig",
    "telemetry",
    "traces",
    "uploads",
];

const CLAUDE_STATE: &str = ".claude.json";

const CODEX: [&str; 37] = [
    ".codex-nfs-migration.lock",
    ".sandbox",
    ".sandbox-bin",
    ".sandbox_migration",
    ".sqlite-maintenance.lock",
    ".tmp",
    "app-server-control",
    "app-server-daemon",
    "attachments",
    "cache",
    "cloud-config-bundle-cache.json",
    "db-backups",
    "external_agent_session_imports.json",
    "history.jsonl",
    "installation_id",
    "ipc",
    "log",
    "mcp-oauth-locks",
    "memories",
    "memories_extensions",
    "memories_v2",
    "mention_usage.json",
    "models_cache.json",
    "packages",
    "plugins",
    "project-metadata-locks",
    "proxy",
    "rollout-migrations",
    "session_index.jsonl",
    "session_index.jsonl.lock",
    "shell_snapshots",
    "tmp",
    "vendor_imports",
    "version.json",
    "visualization-viewers",
    "visualizations",
    "skills/.system",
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
    let names: &[&str] = match harness {
        Harness::Claude => &CLAUDE,
        Harness::Codex => &CODEX,
    };
    for name in names {
        remove(&home.join(name));
    }
    for entry in std::fs::read_dir(home).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let written = match harness {
            Harness::Claude => name
                .strip_prefix(CLAUDE_STATE)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.')),
            Harness::Codex => codex_database(&name),
        };
        if written {
            remove(&entry.path());
        }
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

fn remove(path: &Path) {
    if is_link(path) {
        let _ = remove_link(path);
    } else if std::fs::remove_dir_all(path).is_err() {
        let _ = std::fs::remove_file(path);
    }
}
