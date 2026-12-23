use std::path::Path;

use super::claude_state::{holds_only_known_state, is_state_file};
use super::instance_homes::Harness;

const WHOLE: &str = "**";

const UUID_LENGTH: usize = 36;

const CLAUDE: &[&str] = &[
    ".last-cleanup",
    ".last-update-result.json",
    ".update.lock",
    "cache/changelog.md",
    "cache/model-capabilities.json",
    "cache/model-catalog/{uuid}-{hex}-cc.badges.json",
    "cache/model-catalog/{uuid}-{hex}-cc.json",
    "debug/{uuid}.txt",
    "history.jsonl",
    "image-cache/{uuid}/{digits}.{letters}",
    "mcp-needs-auth-cache.json",
    "paste-cache/{hex}.txt",
    "plugins/store/cc-plugin-{name}_builtin-{hex}.json",
    "plugins/store/cc-plugin-{name}_builtin-{hex}.json.tmp.{hex}",
    "policy-limits.json",
    "policy-limits.json.stamp.json",
    "remote-settings-consent.json",
    "remote-settings.json",
    "session-env/{uuid}/{letters}-hook-{digits}.sh",
    "sessions/{digits}.json",
    "sessions/{digits}.{hex}.key",
    "shell-snapshots/snapshot-{letters}-{digits}-{letters}.sh",
    "shell-snapshots/snapshot-{letters}-{letters}.sh",
    "stats-cache.json",
    "telemetry/1p_failed_events.{uuid}.{uuid}.json",
    "usage-data/facets/{uuid}.json",
    "usage-data/report.html",
    "usage-data/session-meta/{uuid}.json",
];

const CODEX: &[&str] = &[
    ".codex-nfs-migration.lock",
    ".sandbox-bin/**",
    ".sandbox/**",
    ".sandbox_migration",
    ".sqlite-maintenance.lock",
    ".tmp/.staging-cleanup.lock",
    ".tmp/.staging.lock",
    ".tmp/.staging/marketplace-{letters}-{letters}/**",
    ".tmp/plugins-backup-{letters}/**",
    ".tmp/plugins-clone-{letters}/**",
    ".tmp/plugins.sha",
    ".tmp/plugins.sync.lock",
    ".tmp/plugins/**",
    ".tmp/rollout-compression.lock",
    ".tmp/rollout-maintenance.lock",
    "app-server-control/app-server-control.sock",
    "app-server-control/app-server-startup.lock",
    "app-server-daemon/app-server-updater.pid",
    "app-server-daemon/app-server-updater.pid.lock",
    "app-server-daemon/app-server-updater.stderr.log",
    "app-server-daemon/app-server.pid",
    "app-server-daemon/app-server.pid.lock",
    "app-server-daemon/app-server.stderr.log",
    "app-server-daemon/daemon-updater.pid",
    "app-server-daemon/daemon-updater.pid.lock",
    "app-server-daemon/daemon-updater.stderr.log",
    "app-server-daemon/daemon-updater.stderr.log.previous",
    "app-server-daemon/daemon.lock",
    "app-server-daemon/daemon.pid",
    "app-server-daemon/daemon.pid.lock",
    "app-server-daemon/daemon.stderr.log",
    "app-server-daemon/daemon.stderr.log.previous",
    "app-server-daemon/loaded-threads.json",
    "app-server-daemon/settings.json",
    "cache/codex_app_directory/{hex}.json",
    "cache/codex_apps_server_info/{hex}.json",
    "cache/codex_apps_tools/{hex}.json",
    "cache/remote_plugin_catalog/{hex}.json",
    "cloud-config-bundle-cache.json",
    "external_agent_session_imports.json",
    "goals_{digits}.sqlite{side}",
    "history.jsonl",
    "installation_id",
    "ipc/ipc.sock",
    "log/codex-login.log",
    "log/codex-tui.log",
    "logs_{digits}.sqlite{side}",
    "mcp-oauth-locks/file-store.lock",
    "mcp-oauth-locks/secrets-store.lock",
    "mcp-oauth-locks/{hex}.enterprise-credential-version",
    "mcp-oauth-locks/{hex}.enterprise-generation",
    "mcp-oauth-locks/{hex}.lock",
    "memories_v2_{digits}.sqlite{side}",
    "memories_{digits}.sqlite{side}",
    "mention_usage.json",
    "models_cache.json",
    "queue_{digits}.sqlite{side}",
    "session_index.jsonl",
    "session_index.jsonl.lock",
    "shell_snapshots/{uuid}.tmp-{digits}",
    "shell_snapshots/{uuid}.{digits}.ps1",
    "shell_snapshots/{uuid}.{digits}.sh",
    "skills/.system/**",
    "state_{digits}.sqlite{side}",
    "thread_history_{digits}.sqlite{side}",
    "tmp/arg0-{letters}/codex-arg0{letters}/**",
    "tmp/arg0/codex-arg0{letters}/**",
    "turn_metadata_{digits}.sqlite{side}",
    "version.json",
];

pub(super) fn remove_by_products(harness: Harness, home: &Path) {
    let known = match harness {
        Harness::Claude => {
            remove_claude_state(home);
            CLAUDE
        }
        Harness::Codex => CODEX,
    };
    remove_known(home, known);
}

fn remove_known(folder: &Path, known: &[&str]) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let (name, path) = (entry.file_name(), entry.path());
        let (Some(name), Ok(kind)) = (name.to_str(), entry.file_type()) else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        if !kind.is_dir() {
            if known.iter().any(|known| is_named(name, known)) {
                let _ = std::fs::remove_file(path);
            }
            continue;
        }
        let inside: Vec<&str> = known
            .iter()
            .filter_map(|known| known.split_once('/'))
            .filter(|(folder, _)| is_named(name, folder))
            .map(|(_, inside)| inside)
            .collect();
        if inside.contains(&WHOLE) {
            let _ = std::fs::remove_dir_all(path);
        } else if !inside.is_empty() {
            remove_known(&path, &inside);
            let _ = std::fs::remove_dir(path);
        }
    }
}

fn is_named(name: &str, known: &str) -> bool {
    let Some((start, rest)) = known.split_once('{') else {
        return name == known;
    };
    let (Some(name), Some((part, rest))) = (name.strip_prefix(start), rest.split_once('}')) else {
        return false;
    };
    let fits: fn(char) -> bool = match part {
        "side" => return ["", "-wal", "-shm", "-journal"].contains(&name),
        "digits" => |c| c.is_ascii_digit(),
        "hex" => |c| c.is_ascii_hexdigit(),
        "letters" => |c| c.is_ascii_alphanumeric(),
        "name" => |c| c.is_ascii_alphanumeric() || c == '-',
        _ => |c| c.is_ascii_hexdigit() || c == '-',
    };
    let end = match part {
        "uuid" => UUID_LENGTH,
        _ => name.find(|c| !fits(c)).unwrap_or(name.len()),
    };
    name.split_at_checked(end).is_some_and(|(held, left)| {
        !held.is_empty() && held.chars().all(fits) && is_named(left, rest)
    })
}

fn remove_claude_state(home: &Path) {
    let mut states = Vec::new();
    for folder in [home.to_path_buf(), home.join("backups")] {
        if !std::fs::symlink_metadata(&folder).is_ok_and(|meta| meta.is_dir()) {
            continue;
        }
        let Ok(entries) =
            std::fs::read_dir(folder).and_then(Iterator::collect::<Result<Vec<_>, _>>)
        else {
            return;
        };
        let state = |entry: &std::fs::DirEntry| {
            is_state_file(&entry.file_name().to_string_lossy())
                && entry.file_type().is_ok_and(|kind| kind.is_file())
        };
        states.extend(
            entries
                .iter()
                .filter(|entry| state(entry))
                .map(|entry| entry.path()),
        );
    }
    if states.iter().all(|state| holds_only_known_state(state)) {
        for state in states {
            let _ = std::fs::remove_file(state);
        }
    }
}
