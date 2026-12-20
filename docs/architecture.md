# Current implementation architecture

This diagram maps the Rust workspace. Product topology is canonical in [`VISION.md`](../VISION.md). Security and evidence remain in [`SECURITY.md`](../SECURITY.md) and [`TESTING.md`](../TESTING.md).

## Rust workspace crates

Arrows mean “depends on.” This graph includes current Cargo workspace members only.

```mermaid
flowchart TD
  MC[meta-harness-cli] --> M[meta-harness-core]
  L[liquid_bridge] --> M
  L --> LS[liquid-storage]
  L --> LC[liquid-core]
  L --> LCH[liquid-channel]
  LC --> LCH
  LS --> LC
  LC --> AR[liquid-app-runtime]
  L --> AR
  LCH --> AR
  LCLI[liquid-cli] --> LCH
```

The package manifests are the executable dependency source of truth; `scripts/module_boundaries.py` fails when this graph and theirs differ. Test-only dependencies are omitted.

Liquid crates and their responsibilities: [liquid/README.md](../liquid/README.md).

Meta-Harness crates: `meta-harness-core` holds the service and its API, the client that `meta` and Liquid use, remote access and host links, the central configuration, the pinned T3 Code server and its client protocol, and the host, thread and Git model. `meta-harness-cli` is `meta`: the service, configuration, remote access, host links and the login service.

## Boundaries

`scripts/module_boundaries.py` enforces the rules marked *checked*; `--report` prints edge counts, the widest fan-out and the files over 1000 and functions over 100 logic lines, which are audit signals, never failures (AGENTS.md).

- **Products:** Meta-Harness crates depend on no Liquid crate; Liquid reaches Meta-Harness only as a client through `meta-harness-core` (ADR-0215, [VISION.md](../VISION.md#integration-and-ownership)). *Checked* by the graph above.
- **Engines:** only `liquid_bridge` uses flutter_rust_bridge (ADR-0216), only `liquid-app-runtime` QuickJS ([App code](concept/liquid-client-architecture.md#app-code)), and only `liquid-storage` and Meta-Harness's own store SQLite ([Storage](concept/liquid-client-architecture.md#storage)). *Checked.*
- **Flutter:** Dart reaches Rust only through the generated `liquid/app/lib/src/rust/`; widgets read typed view models and emit intents and never write storage ([Layers](concept/liquid-client-architecture.md#layers)).
- **Modules:** the top-level modules of `meta-harness-core`, `liquid-core` and `liquid_bridge` (each `api/` file its own) and the areas under `liquid/app/lib/src` (each folder or top-level file) form no new dependency cycle. The cycles that exist are listed in `scripts/module_cycles.txt`, which may only shrink: `--prune` drops the fixed ones. *Checked.*

| Component | Module groups (responsibility) |
|---|---|
| `meta-harness-core` | `service/`, `api`, `remote/`, `hosts/` (the service, its API and client, remote access, host links); `host/`, `thread/`, `thread_*`, `agents`, `handoff`, `composer`, `annotation`, `attachments`, `review`, `statistics`, `event`, `files`, `context` (the host, thread and agent model); `config/`, `host_settings` (configuration); `t3/` (the T3 Code server and protocol); `git/` (Git and GitHub); `store` (SQLite); `platform`, `util`, `visible` (OS helpers) |
| `liquid-core` | `model`, `id`, `order`, `sort_key`, `patch`, `text_diff` (object model); `mutation`, `role`, `agent*` (the pipeline, its Role gate and grants); `workspace*`, `section*`, `tab`, `connection`, `link_index`, `search`, `markdown`, `attachment` (Workspace reads and writes); `revision*`, `history`, `purge`, `proposal`, `review`, `store` (History and persistence); `database*`, `formula`, `calculation`, `chart`, `total`, `row_json`, `drawing`, `automation` (Tables and Blocks); `app*`, `mcp_value`, `skill_file` (Apps and agents' files); `capability*`, `source`, `cli` (Capabilities, Sources and `liq` commands) |
| `liquid_bridge` | `api/*` (the calls the generated Dart bindings expose, one file per app area); `convert`, `stream`, `subscriptions` (types and delta streams); `channel`, `threads` (the Workspace channel); `replica_store`, `keys` (the replica and its key); `app_query`, `app_view` (App queries and views) |
| `liquid/app/lib/src` | `rust/` (generated bindings); `session/` (Meta-Harness connections and shared session state); `agent/`, `agent_hosts/`, `browser/`, `capabilities/`, `diff/`, `settings/`, `terminal/`, `whiteboard/`, `workspace/` (feature areas); `theme/`, `controls`, `menu`, `text`, `format`, `highlight`, `shortcuts/`, `settings_file`, `random_hex` (shared UI and helpers); `app`, `launch`, `settings_page`, `appearance` (the shell) |
