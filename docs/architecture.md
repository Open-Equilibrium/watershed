# Current implementation architecture

This diagram maps the Rust workspace. Product topology is canonical in [`VISION.md`](../VISION.md). Security and evidence remain in [`SECURITY.md`](../SECURITY.md) and [`TESTING.md`](../TESTING.md).

## Rust workspace crates

Arrows mean “depends on.” This graph includes current Cargo workspace members only.

```mermaid
flowchart TD
  MC[meta-harness-cli] --> M[meta-harness-core]
  MC --> ML[meta-harness-launcher]
  L[liquid_bridge] --> M
  LB[liquid-bridge-library] --> L
  M --> V[visible-text]
  M --> PF[plain-files]
  M --> SW[stored-words]
  L --> LS[liquid-storage]
  L --> LC[liquid-core]
  L --> LCH[liquid-channel]
  LC --> LCH
  LS --> LC
  LC --> V
  LC --> PF
  L --> PF
  LC --> SW
  LC --> AR[liquid-app-runtime]
  LC --> HX[hexane]
  L --> AR
  L --> AL[liquid-app-layout]
  LCH --> AR
  LCLI[liquid-cli] --> LCH
```

The package manifests, as `cargo metadata` resolves them, are the executable dependency source of truth; `scripts/module_boundaries.py` fails when this graph and theirs differ. Test-only dependencies are omitted.

Liquid crates and their responsibilities: [liquid/README.md](../liquid/README.md).

Meta-Harness crates: `meta-harness-core` holds the service and its API, the client that `meta` and Liquid use, remote access and host links, the central configuration, the pinned T3 Code server and its client protocol, and the host, thread and Git model. `meta-harness-cli` is `meta`: the service, configuration, remote access, host links and the login service. `meta-harness-launcher` is the [service launcher](concept/V-Spec_MetaHarness.html#updates): the installed `meta` program, the versions beside it and the trial of an update. Only a new installation replaces it, so it stays small and knows no other Meta-Harness crate.

Shared crates: `visible-text` holds the one rule for characters a person cannot see. `plain-files` opens a plain file without hanging on a pipe or following a link by accident, and replaces a file whole. `stored-words` gives an enum one table for the words it is stored under, for reading and writing. None uses another workspace crate.

`hexane` is a stand-in package for Automerge's column library ([supply chain](../SECURITY.md#supply-chain)); `liquid-core` names it but never calls it.

## Boundaries

`scripts/module_boundaries.py` checks the rules marked *checked* and names the file and line of any dependency syntax it cannot follow; `--report` lists edge counts, fan-out and the Dart files over 1000 and functions over 100 lines, which are audit signals, never failures (AGENTS.md). Layer order inside a crate: [D-126](decisions/open-decisions.html#d-126).

- **Crates** (*checked*, dev-dependencies out of scope): the graph above lists the allowed edges. Independently of it, Meta-Harness crates use no Liquid crate (ADR-0215, [VISION.md](../VISION.md#topology-and-ownership-invariants)), `liquid-app-runtime` uses no Liquid crate, `liq` only `liquid-channel` (ADR-0346), and no core crate uses `liquid_bridge`.
- **Engines** (*checked*): only `liquid_bridge` uses flutter_rust_bridge (ADR-0216), only `liquid-app-runtime` QuickJS and the font crates `read-fonts` and `wuff`, and only `liquid-storage` and `meta-harness-core` SQLite ([client architecture](concept/liquid-client-architecture.md#layers)).
- **Flutter:** Dart reaches Rust only through the generated `lib/src/rust/`; session and feature areas may import it, the shared UI (`theme/`, `controls`, `menu`, `text`, `format`, `highlight`, `shortcuts/`, `settings_file`, `random_hex`) may not (*checked*). Target, moved by the next Flutter slice: the shell (`agent/shell.dart` with `app`, `launch`, `settings_page`, `appearance`) becomes a `shell/` area above the feature areas.
- **Shared types** (*checked* by `tests/test_shared_types.py`; ADR-0420): the app uses the types that `shared_types` in `meta-harness-core` and `liquid-core` export as they are; the listed identities cross as text; the other types cross as bridge copies, those with secrets or rights always. Exported types hold only data. Text that others wrote is `ShownName`, `ShownText` or `ShownLines`, which spell out hidden characters on the way to the app; a plain `String` needs a reason in the check's list.
- **T3 Code protocol:** In `meta-harness-core`, `answers!` (`t3/answer.rs`) maps T3 Code fields to Rust. Use `strict` for answers that must deserialize as a whole. Otherwise fields default, lists preserve positions for records without required fields, and `required` or `nonblank` filters incomplete records. Simple commands live in `requests/`. Methods handle decisions and custom reads. See `t3/config.rs` for settings and `t3/projects.rs` for project lookup.
- **App and core** (*checked* by `scripts/app_and_core.py`): the app uses every exported bridge function, and no sentence of 25 characters or more stands in both Rust and Dart; the core sends it or a code. The check matches names, so a function that shares its name with other Dart code passes.
- **Bridge target:** Bridge types shared by several `api/` files move to `api/types.rs`; helpers depend on it, `api/` files not on each other, and exposed contracts stay.
- **Modules:** the folders and top-level files under `liquid/app/lib/src` form no new cycle (*checked*; generated `lib/src/rust/` and `*.g.dart` do not count). The check reads the directives before the first declaration of a valid Dart file; `part of` names an owner, not a dependency. A local URI must be one plain lowercase string that stays in `lib/`; adjacent or triple-quoted URI strings and annotations with type arguments before a directive fail. Existing cycles are listed in `scripts/module_cycles.txt`, which may only shrink against `origin/main`; `--prune` drops fixed ones. Rust module-level rules wait on [D-127](decisions/open-decisions.html#d-127).

| Component | Module groups (responsibility) |
|---|---|
| `meta-harness-core` | `service/`, `api`, `remote/`, `hosts/` (the service, its API and client, remote access, host links); `host/`, `thread/`, `thread_*`, `instruction_sources`, `agents`, `handoff`, `composer`, `attachments`, `review`, `statistics`, `event`, `files`, `context` (the host, thread and agent model); `config/`, `host_settings` (configuration); `t3/` (the T3 Code server and protocol); `git/` (Git and GitHub); `store` (SQLite); `release` (release statements and recovery notices); `platform` (OS processes and files); `util` (text and time helpers) |
| `liquid-core` | `model`, `id`, `order`, `sort_key`, `patch`, `text_diff` (object model); `mutation`, `role`, `agent*` (the pipeline, its Role gate and grants); `workspace*`, `template*`, `liquid_template`, `section*`, `tab`, `connection`, `link_index`, `search`, `markdown`, `attachment` (Workspace reads and writes); `revision*`, `history`, `purge`, `proposal`, `review`, `store` (History and persistence); `database*`, `formula`, `calculation`, `chart*`, `past`, `zone`, `total`, `row_json`, `drawing`, `automation`, `step_condition`, `assign`, `start`, `shared_start`, `row_message`, `several_rows`, `rows_deed`, `trial`, `fill*`, `ai_mark`, `outside_row`, `waiting_run`, `local_model` (Tables and Blocks); `app*`, `mcp_value`, `skill_file` (Apps and agents' files); `capability*`, `source`, `cli` (Capabilities, Sources and `liq` commands) |
| `liquid_bridge` | `api/*` (the calls the generated Dart bindings expose, one file per app area; `api/record.rs` is private); `convert`, `stream`, `subscriptions` (types and delta streams); `host_sets` (the capability sets an agent host gets); `channel`, `threads` (the Workspace channel); `replica_store`, `keys` (the replica and its key); `app_query`, `app_view` (App queries and views) |
| `liquid/app/lib/src` | `rust/` (generated bindings); `session/` (Meta-Harness connections and shared session state); `agent/` (threads, and the shell for now), `agent_hosts/`, `browser/`, `capabilities/`, `diff/`, `settings/`, `terminal/`, `whiteboard/`, `workspace/` (feature areas); the shared UI above; `app`, `launch`, `settings_page`, `appearance` (the shell) |
