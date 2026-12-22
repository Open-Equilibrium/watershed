# Liquid client architecture

This document turns the accepted Liquid client stack (Flutter UI over a Rust Liquid core) and its performance and stability invariants (ADR-0182) into implementation rules. Product behavior is canonical in the [Liquid V-Spec](V-Spec_Liquid.html), targets in [`PLATFORMS.md`](../../PLATFORMS.md), performance evidence in [`PERFORMANCE.md`](../../PERFORMANCE.md#liquid), security in [`SECURITY.md`](../../SECURITY.md) and pass/fail evidence in [`TESTING.md`](../../TESTING.md). The bridge is flutter_rust_bridge v2 (ADR-0186); the History model is ADR-0250, the storage engine ADR-0237 and the CRDT library Automerge 3 (ADR-0238).

## Priority

Input responsiveness and zero loss of acknowledged local changes take precedence over feature completeness. A feature that cannot meet the rules below ships reduced or not at all; it never weakens them.

## Layers

```mermaid
flowchart TD
  UI["Flutter UI<br/>main isolate: input, layout, paint"] -->|"async intents"| BR["Bridge (flutter_rust_bridge v2)"]
  BR --> CORE["Rust Liquid core<br/>mutation pipeline, History, queries"]
  CORE --> ST["Local replica<br/>SQLite with SQLCipher"]
  CORE --> SY["Sync client<br/>committed changes, Automerge merge"]
  SY <--> SS["Sync Server"]
  CORE -->|"bounded deltas"| BR
  BR -->|"per-Block streams"| UI
```

- Rust owns Workspace state, the mutation pipeline, History, queries, storage and sync. Dart holds only rendering state, the in-progress edit of the focused Block, a shown Section's Paragraphs with its edits not yet written (ADR-0329), and a Table's cell writes not yet read back (ADR-0248).
- Widgets read typed view models and emit intents. No widget writes storage or bypasses the mutation pipeline.

## Rules

### Threads and bridge

1. The Dart main isolate only handles input, layout, paint and applying bounded deltas. Storage access, queries, large (de)serialization, diffing, CRDT merge, sync and App code never run on it or on Flutter's platform or raster threads.
2. The Rust core runs on its own worker threads. Every bridge call from Dart is asynchronous; the main isolate never blocks on disk or network. A result applies only to what its call was started for (ADR-0361): Liquid generates the id of anything it creates before the call and places caret or focus by that id at once, and a late result writes only under its own key, never to whatever is open or focused then; where only the bridge returns an id, the person's next click or key drops a pending placement. `liquid/app/test/no_ui_after_await_test.dart` enforces this. The Workspace crosses the bridge through a few message-shaped calls (apply a mutation, subscribe to a resource's deltas, query, close), plus attachment calls that move a file by path; only pasted images and the images and PDFs Liquid shows, at most 100 MiB, cross whole (ADR-0305, ADR-0307). Their Rust mutation and delta types are the schema that UI, CLI/API, external agents and sync share, so replacing the bridge touches only these calls (ADR-0216). flutter_rust_bridge v2 stays, with exact pins and CI's regeneration check, while it holds these rules (ADR-0186).
3. The bridge carries bounded deltas addressed by stable IDs and a per-resource sequence. It never carries a whole Page tree, a whole Database or an unbounded list. Opening a View transfers one bounded snapshot of what its viewport needs. The Workspace calls send a change as its resource and sequence only (a Page title's rename names its Page in the area's Pages resource), and the reader then queries the window it shows, at most 500 items, or for a Board's columns at most 500 rows for each group; an arranged Page reads all its Views' places in such windows (rule 5).
4. Rust pushes updates as asynchronous streams and shares one producer per resource across synchronized Views. When the UI falls behind, Rust coalesces pending deltas per resource to the latest sequence instead of queueing every intermediate state; a consumer that detects a sequence gap requests a fresh bounded snapshot. The agent surface batches streaming text for 50 ms as T3 Code does and holds a bounded window of unconfirmed events; past it, only partial output is dropped and Liquid reloads the Chat from a snapshot (ADR-0272, ADR-0290). Other events are never dropped: the bridge stops taking them from the core instead, which pauses the agent. Target: the Workspace calls still send each change at once, without coalescing yet.

### Workspace channel

1. While a Workspace is open, `liquid_bridge` serves one owner-only Unix socket that `liq` calls over: one JSON line per request and per answer, on a socket in a 0700 folder under Liquid's support folder, with its path from `liquid_channel::socket_path`. Its access guarantees are in [SECURITY.md](../../SECURITY.md#liquid-workspace-access--external-agent-edits).
2. Requests, answers and concurrent clients are capped by constants in `liquid-channel`; a refusal names the cap. `page import` streams file contents from liq's own process, and Liquid asks back only for the images those files link: Liquid never opens a path an agent names. A call acts as its thread's agent actor and its grant decides what it may do ([SECURITY.md](../../SECURITY.md#liquid-workspace-access--external-agent-edits), ADR-0346). A grant a thread requests waits for the person as a card in the Chat ([design guidelines](../design/guidelines.md#patterns)).
3. The channel is optional: a Workspace that cannot serve it still opens, keeps the reason for its status notice and writes it beside the socket as `channel-off`, which `liq` reports as `channel_off`. A thread's profile is kept beside the socket in `threads.json`; an allowed grant with the default expiry ends when a later listing of its agent host no longer holds its thread live, archived or deleted.

### Agent skills and the built-in thread

1. At each start Liquid points the liq link ([glossary](../../GLOSSARY.md)) at the `liq` beside its executable, creating or atomically replacing the symlink. A link already correct is left alone; a failure is the Workspace channel notice (`liquid_channel::point_liq_link`).
2. Liquid agent skills ([glossary](../../GLOSSARY.md)) are `liquid/liquid-cli/skills/<name>/SKILL.md`, with the link's path filled in (`liquid-bridge` `api/skills.rs`). Capabilities list them beside the Workspace's own skills (`api/capabilities_area.rs`), so each apply sends them to the following hosts ([SECURITY.md](../../SECURITY.md#liquid-workspace-access--external-agent-edits)).
3. `liq help workspace`, `tables` and `apps` and `help --agent` print from the command table in `liquid-channel`, so the skills point to them instead of repeating commands.
4. The built-in thread is an ordinary thread started with the person's harness, model and permissions (`start_built_in`); its id is recorded as `liquid-ai` in the support folder's `threads.json` before the start, so a `liq` call picks that profile. The header and grant card name Tide.

### Rendering

5. Pages build only Views that intersect the viewport plus a bounded cache extent; an arranged Page reads all its Views' places, 500 at a time, and builds only the tiles near the viewport, placed from measured tile heights (ADR-0312). Those heights persist in the replica's [device table](../../GLOSSARY.md#liquid-primitives), the oldest of its values dropped first, so an arranged Page places its tiles before they are built. A flow Page keeps each View's laid-out height there too, as its floor until the View is laid out, and a Section builds only the Paragraphs near the viewport.
6. Each Block View subscribes only to its own Block's stream and is its own repaint boundary. Editing Block A never rebuilds the Page or the Explorer and never repaints another Block; the Page subscribes only to View order and layout.
7. Text input, selection and IME composition live in the focused Block's controller and render in the next frame without awaiting the bridge; the resulting mutation crosses the pipeline asynchronously. No editor package is used: super_editor laid out every Paragraph and appflowy_editor keeps a node per Paragraph; the core marks only where Automerge's expand rules differ. A Section applies ⏎, ⌫ and typing to its own Paragraphs at once and writes them as the core's edits, in order; a split, join or Block inserted in its text goes into the same order, and quitting waits for it (ADR-0329). A Table's written cell values show once read back, within milliseconds (ADR-0248). Edit controls are enabled only where the effective permission already allows the write, and a later pipeline rejection reverts the local edit visibly.
8. Whiteboard, wide Table and complex App Views use their own viewport slicing; a Whiteboard draws only the elements in view and outlines each stroke once, and an annotated document draws only its pages in view, each at the size shown, and reads the ink of those and the two pages below them, from the first in view, at most a board's points per read (ADR-0306, ADR-0307).

### Durability and sync

9. A local change is acknowledged only after the core has durably committed it, together with its History Action, to the local replica. The editor may group consecutive keystrokes into one commit; only unacknowledged input can be lost in a crash.
10. Sync sends only durably committed changes and tracks its progress in the local replica. A committed change that awaits sync is never rewritten or dropped; later edits are new changes. Network state never gates or delays the local commit.
11. Sync uses Automerge 3 (ADR-0238); Liquid adds no custom conflict-resolution algorithm. The Workspace, each area's Page tree and each Page are separate documents, so the Explorer opens without loading Pages; each document's top-level structure is created once in its first change, removal marks an object deleted instead of deleting it, received changes are checked by their operations against an index of where each object was created rather than by the visible state, each View moves by writing inside its own object, Connections and Automations left dangling by a concurrent deletion follow one deterministic read rule (a Connection to a deleted Block needs attention, an Automation the Block owned counts as deleted and one that uses it needs attention), a denied change also refuses that device's later changes to the Page until it undoes the change and sends its later work again (ADR-0224), and a replica asks for the changes after the newest changes both replicas share, because Automerge ignores heads it does not know. Remote changes merge through that library; sync never resets local state to a remote snapshot or drops unsynced local changes outside that merge. A Block of a kind a later version adds keeps its place on the Page as a placeholder that only moves or goes, and is never read or changed as another kind.
12. Connection loss, suspension or termination by the OS, including Android background limits, leaves committed changes and sync progress intact. When the app is paused the UI hands the focused edit to the core; on resume the sync client retries from its durable cursor.

### Resources

13. Table Views read their rows in bounded windows as they scroll into view. Sorting, filtering, grouping and aggregation run in Rust against indexes; Charts and Formulas receive computed results, not source rows.
14. Every stream subscription, native handle and Dart listener has exactly one owner, normally the View widget, and is released when that owner is disposed or its Page closes. Cancelling a Dart stream drops the corresponding Rust producer; for the Workspace calls, `follow` in the app closes the subscription. A Page that no subscription follows leaves memory after each call, so the app follows the Pages it shows and edits.

### Storage

15. The local replica is SQLite in write-ahead-log mode, encrypted with SQLCipher, with FTS5 for Command Center search (ADR-0237). Its key lives in the operating system's keystore (who may read it: [SECURITY.md](../../SECURITY.md#liquid-workspace-access--external-agent-edits), ADR-0254); attachments are kept in that encrypted database too, in parts of at most 1 MiB, named by the SHA-256 of their file's bytes, each part its own commit (ADR-0305). Commits synchronize fully, on Apple systems with F_FULLFSYNC, so an acknowledged change survives a power loss. SQL stays inside `liquid-storage` behind typed reads and writes, so no other crate depends on the engine and replacing it touches only that crate and a one-time migration.

### App code

16. App code runs only in an [App worker](../../GLOSSARY.md#liquid-primitives) (ADR-0339, ADR-0340), which its host confines before sending it code: Seatbelt on macOS now, Linux and Windows with their clients. The worker builds an App's files in memory and runs them in QuickJS-NG under the limits in [`limits.rs`](../../liquid/liquid-app-runtime/src/limits.rs), which `liq help --agent` prints; messages and the build cache are bounded, and the cache is in memory only and never synced. `liquid-core` hosts the worker's channel; `liquid-app-runtime` never depends on `liquid-core` ([SECURITY.md](../../SECURITY.md#liquid-app-runtime)).
    - **Data:** every read or write is an `ask` the host answers or refuses; a refusal fails the call even if App code catches it. A query cannot write; an action's writes apply as one Action after the call, or none do. A person's action starts the Automations its changes would start; an Automation's run starts none (ADR-0345). An App reaches a Table it does not own only through a [Connection alias](../../GLOSSARY.md#liquid-primitives) bound to a Table id (ADR-0348).
    - **Live queries** rerun after a write touches their read set, outside the Workspace lock except for each host read, so a slow query never delays a write; results flow through a one-result credit window.
    - **Views** run in a separate view worker; a render returns one bounded JSON tree of elements with their computed styles, and a view reaches data only through `useQuery` and `useAction` as the viewer's Role.
    - **Drafts and versions:** each draft edit, apply, discard and restore is one Action through the mutation pipeline under the App's own rights; a version points at the Action that applied it, so restore reads older files through History.
    - **Check sessions:** `app check` runs the draft in an in-memory fork of the data it touches, so no write reaches real data and an action also carries out what the agent could only propose; a session ends when the draft changes or the thread's grant is allowed again, denied or revoked; `--done` records only a run without errors.
    - **App render:** `app render` opens the draft on such a fork and starts Liquid's own program a second time, hidden, to draw it with the same App CSS; the fork and worker stay in the first process, the two exchange lines over pipes, and the Workspace lock is held only to copy the data. `liq` replaces the picture file only once the new one is whole.

## Risks against the current V-Spec

- **CRDT merge versus Roles:** every replica applies received changes through its own mutation pipeline ([`SECURITY.md`](../../SECURITY.md)), so a change one replica rejects and another accepts breaks convergence. Roles must therefore reject such a change identically on every replica, as ADR-0238's spike showed with rule 11.
- **Sync security from existing parts (status 2026-11):** most mechanisms of the V-Spec's [sync section](V-Spec_Liquid.html#sync) map to mature building blocks: Automerge 3 actors and change hashes for attributed, hash-linked changes; P-256 device signatures (Secure Enclave, TPM) in an envelope beside each change; HPKE or age to wrap per-area keys per device; a recovery key and device approval as Matrix does them; signed grants as Biscuit does them; an organization's own key management for the Sync Server's keys. Automerge's own access layer, [Keyhive](https://github.com/inkandswitch/keyhive), with Beelay's successor Subduction, is pre-alpha and signs with Ed25519, which the Secure Enclave and TPM cannot hold, so Liquid does not build on it.
- **Four corners left to design:**
  - *Refused change under concurrent edits:* partly solved. Replicas apply only changes the Sync Server accepted; a device whose change was refused rebuilds at its last accepted heads (`fork_at`) and replays its later work as new changes ([BFT CRDTs](https://martin.kleppmann.com/papers/bft-crdt-papoc22.pdf)). Showing the person what was undone remains.
  - *Revocation with offline devices:* partly solved. Per-area key epochs with wrapped keys per device and epoch on the Sync Server, as [MLS](https://www.rfc-editor.org/rfc/rfc9420) does; the rule for writes an offline device made under the old epoch after its revocation is open, and revocation never retracts what a device already read.
  - *Purge against signed, hash-linked history:* open for sync; a replica already purges locally by rebuilding a document without its history (ADR-0323). Automerge 3 cannot remove history, and later change hashes cover the purged operations; a purge needs a new baseline, a signed purge Action and every replica refusing the old lineage, including offline ones. Needs a spike before sync ships.
  - *Server checks under end-to-end encryption:* partly solved. The server checks only the envelope: signature, grant, write right on the area, key epoch and size; finer checks such as protected Pages move to the clients and must give identical results everywhere, which the first corner's rollback then enforces. Which envelope fields stay visible is open.
- **Variable-height virtualization:** Views whose height is unknown until built cause scroll jumps; rule 5's persisted heights are the mitigation and need observational evidence.
