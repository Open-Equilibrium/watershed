# Plan

Open implementation work per milestone, with deliverables and a Definition of Done (DoD). Performance architecture and evidence are canonical in `PERFORMANCE.md`.

## MVP boundary

Watershed builds no Watershed-specific **project-code** VCS engine. Liquid's workspace history (M3) and the Git integration for agent projects (ADR-0282) are not project-code VCS: see [SECURITY.md](SECURITY.md#mvp-vcs-boundary).

## Sequencing and adoption

Build Meta-Harness, then Liquid. This order validates multi-agent orchestration, then the integrated workspace, without letting the broadest surface block earlier validation. Both remain independently usable layers of one platform; integration is canonical in `VISION.md`.

The initial adoption wedge is technical teams that need measurable and reversible AI-agent work. Do not attempt a separate Liquid adoption motion before the Meta-Harness wedge is validated.

## Dependency follow-ups

Approved after the dependency audit of 2026-11-23.

- A supported OpenSSL for SQLCipher before Liquid builds for Linux, Windows or Android (ADR-0319).
- Before Android: keyring-core with a store per platform. Before Windows or Android: native_toolchain_rust 1.1.1 or later in the lock.
- Before each product's first release: third-party notices in every bundle for SQLCipher, OpenSSL and the linked Rust crates.
- Before Liquid builds for Windows ARM64 or Android: a clang toolchain in CI for aws-lc-sys (ADR-0354). Take AWS-LC 5.13 or later once an aws-lc-sys release vendors it.

## T3 Code parity follow-ups

Liquid's agent surface copies T3 Code's GUI 1:1 (ADR-0350). Open gaps:

- Browser: screen recording, once its capture is chosen (WebKit snapshots or ScreenCaptureKit with macOS's Screen Recording permission).
  - Server browser tabs: downloads, file choosers, popups and sign-in dialogs; T3's page for a failed load; keyboard choice in a page's select menu; the floating preview when the right panel closes; moving a page to another agent host's browser.
- Voice input: T3's microphone in the composer and the annotation editor, with its speech models.
- Files: Office previews ([D-123](docs/decisions/open-decisions.html#d-123)).
- Workflows: live run updates; the run feed with its references and linked threads; keys in the Needs you queue; the editor's warning when its file changes on disk; the other Labs settings.
- Usage: environment and provider filters, the Day/Hour breakdown table and the model dialog, type and speed share bars, custom model prices (“Custom model prices”), reset credits and ChatGPT shared usage, the partial-scan notice, and remembering the last tab and window.
- Sidebar: the issue, subagent, terminal, provider and Woke badges and the hover card's model and handoff lines (Meta-Harness does not carry them yet), and a thread's linked issues and pull requests in its right panel; Guest Request and Plan Ready words; multi-select actions; Turn into project, Filter by project, Find in thread, New thread on a branch, Auto-settle behavior; thread groups (T3 0.1.16 beta).
- Mermaid diagrams in Markdown: deferred, since agents show diagrams as HTML renders; merman 0.12.3 was checked and needs two unmaintained font crates.
- HTML renders: links and images that open from the page, the `htmlPreviewWidth` setting.
- Chat: provider setup banners (needs installed, auth and setup fields from Meta-Harness and the bridge); the Tool calls area growing with expanded rows; the “Worked for” timestamp.

## Review follow-ups

Confirmed by the review of the merged T3 Code parity work in December 2026, open:

- Agent moves: a transfer that fails waits for the next service start; an edit made while the other host adopts the agent is lost; a failed adoption can leave routines and memory behind, and a failed import a partly replaced memory; memory files are opened by path after their folder was listed.
- Meta-Harness: a thread whose launch succeeds but whose follow fails is reported as not started.
- Liquid: a purge does not say when the write-ahead log could not be truncated; a chain of charts over calculations restarts the depth limit; a first open interrupted between key and database blocks the next one; remembering a thread overwrites an unreadable `threads.json`; saving a filter or automation again drops the linked rows its value names.

## Milestones

### M2 — Meta-Harness MVP

**Wedge:** Meta-Harness orchestration wedge — run agents durably, observably and together across harnesses, model providers and devices, leaving governance to each harness (ADR-0252). Emphasize transparent, self-hostable, AGPL-aligned control; do not frame this as a monetization step.

M2 delivers Meta-Harness as a **self-contained, host-scoped headless control plane** with CLI/API/service surfaces — usable without Liquid. Each instance controls only CLI agents on its own host. Its public API is one command set over a private local connection on the host and an authenticated network connection remotely (ADR-0185). Liquid integrates later as a client of one or more instances. Full product/runtime detail: [`docs/concept/V-Spec_MetaHarness.html`](docs/concept/V-Spec_MetaHarness.html).

**Deliverables:**

- Meta-Harness CLI run, session, schedule and metrics commands.
- Persistent agents (ADR-0283): sharing with Can use and Can edit once the Liquid account exists.
- Host links through the Liquid account and an end-to-end relay (ADR-0285); Tailscale carries them until then (ADR-0299).
- Moving a thread whose host is offline, through the account's sync (ADR-0284, ADR-0289); until then T3 Code's handoff moves a thread only while both hosts answer (ADR-0350).
- Left from the Meta-Harness review gate: uninstall on Windows when the installation and the temporary folder lie on different volumes; a child that starts its own session escaping T3's process group at stop; install and uninstall running at once on one prefix; a Windows contract check that the ACP agent ends with the service; a way to add an ACP agent such as Flow Agent to Meta-Harness's T3 server other than editing that server's `settings.json` (no CLI or Liquid path yet).
- API/protocol surface for Liquid and BYOA: session registry, live event and transcript streams, artifact/log/handoff queries, config read/write proposals, agent schedule/trigger control, answers to a harness's own approvals and questions, revert.
- Control plane: session registry, routing, task state, attention state and agent schedule/trigger skeleton.
- Reference scenario for schedules: a scheduled agent keeps a news feed as a database page in Liquid and changes it only with the approval its Workspace Role requires, as `disler/pi-durable-news-agent` does with its own app.
- Orchestration tools for agents: T3 Code's own, across hosts through its peer links (ADR-0253, ADR-0288, [V-Spec](docs/concept/V-Spec_MetaHarness.html#orchestration)): an agent starts, messages, reads, steers and stops subagents of any harness and model, on other agent hosts too, and hosts link through the Liquid account (ADR-0285).
- Event/transcript ingestion from agents; artifact/log/handoff indexing (logs, structured summaries, host-provided diffs, handoff packs, checkpoints).

**DoD:** monitor, steer and configure at least two different CLI agents on one agent host from one control surface, with both represented through one normalized session/event model; reject attempts to claim or control a process on another host; run without Liquid; expose the public API/protocol over both connections; resolve shared config without duplicated per-agent config directories for the same capability; require approval plus an audit record for every sensitive config change; and let a session on one host start, message, steer and stop a subagent of another harness on another agent host through the orchestration tools.

### M3 — Liquid (staged standalone workspace product)

**Wedge:** prove safe human/agent co-editing of local-first Workspace state with attributed, reviewable and reversible History. Liquid remains useful without agents, network or a hosted service. Do not build a generic Notion clone.

The target product is canonical in [`docs/concept/V-Spec_Liquid.html`](docs/concept/V-Spec_Liquid.html). M3 is staged so workspace fundamentals prove value before sync, community extensions and broad integrations. Chat between people and a calendar follow after Release 1 (ADR-0236). Review leftovers are tracked as GitHub issues [#62](https://github.com/Open-Equilibrium/watershed/issues/62), [#63](https://github.com/Open-Equilibrium/watershed/issues/63) and [#65](https://github.com/Open-Equilibrium/watershed/issues/65).

#### Liquid agent surface — early slice

The macOS Liquid app runs its agent sessions on a pinned T3 Code server through the Meta-Harness service (ADR-0215, ADR-0280). Open:

- Say in the Diff panel exactly what it covers (ADR-0222), copying T3 Code's wording where it has one.
- Android follows with host links (ADR-0285).
- A stream from another host says why it ended, and Liquid shows it (ADR-0327).
- Left from the Liquid look ([mockups](docs/design/mockups/liquid-look.html)): the review popup collapsing to a strip in the Page's end margin; old values struck through in review marks, which needs the old value from the bridge; the title zone's “N changes to review” and the Edited line after Section edits from Automations or another device, which need a Page-wide notification from the bridge; and dragging the window by its top row while a dialog or full-window overlay is open. Tabs joined to the Page card and Tide's own tab come with the app's structure below.
- Git only where it applies ([mockup](docs/design/mockups/liquid-git-where-it-applies.html)): review requests and assigned issues arrive in the Inbox; a card's branch after git init waits for T3, which keeps a listed thread's branch empty after git init (0.1.16, pinned by a contract test).
- GitHub repositories as Sources: a repository's pull requests, issues and branches as Tables in the Workspace, with parameters for agents (ADR-0360).
- Threads and agent profiles per Workspace (ADR-0366).
- Left from Capabilities (ADR-0360, ADR-0362): scripts and MCP servers appear on Pages only as synced Views ([look](docs/design/mockups/liquid-look.html)); each agent's memory as Pages, `{{name}}` parameters, secrets in an MCP server's configuration and its tool list; agents' Page edits in the Area held like their Code Block edits (grants); instruction names beyond ASCII once Page titles allow them; a per-host live feed of thread requests, so the status bar names a secret, question or approval request in a thread out of view, and the secret card can say it waits in the thread on another device.
- Capabilities arrangement and sources (the catalog and per-agent assignment model in design may change these): user-made folders that only Liquid shows, such as `liquid-defaults`, order skills and other items, and nothing moves on a host; the Liquid chip on skills goes. Scripts come with a skill, and Tide creates the skill for existing scripts. CLIs no agent uses are listed, each linking to its Source when one exists, else opening the file panel. Instructions show their scope, “for every project on this host”. Check whether the pinned Claude Code reads a user-level AGENTS.md, so one file can replace CLAUDE.md. Harness system instructions are overridden only where the harness supports it (e.g. Pi Coding Agent).
- Capabilities code workload: a fixed, report-only observation of typing in a 256 KiB Capabilities Code Block until it settles, then SetCodeText, tree reload, host check and an apply round for each following host ([PERFORMANCE.md](PERFORMANCE.md#liquid)).

#### M3a — Local Workspace foundation

- Left from Sections as rich text (ADR-0322, ADR-0329): typing on a real Mac again in the app, checking the spike's failures — ⏎ after a Space-converted candidate, ⇧ with arrows extending one selection, ↑ into an empty Paragraph, the caret's full height — and its passes.

**M3a DoD:** offline, a user can create and navigate Pages/Sources, act immediately on a blank Page, edit and connect Blocks, reuse a Block through synchronized Views, arrange the Page responsively, assign a Role, run a simple Automation and recover the tested deletion cascade through History.

#### After M3a

- Linux, Windows and Android follow with their clients, each keeping the database key in its operating system's keystore (ADR-0237); `liquid-core`'s CI, which runs Automerge on Linux and macOS, adds Windows and Android with them (ADR-0238). Each brings the picker's "Select folder" button (ADR-0330) on the desktop, a clipboard reader for pasted links, as macOS has, and a PDF renderer: Windows.Data.Pdf, Android's PdfRenderer, one for Linux decided with its client (ADR-0307).
- The app's structure (ADR-0239, ADR-0241), starting with Page tabs as the next Liquid slice after GitHub Sources, so a new Page opens in its own tab: tabs with splits, Tide's tab, Chats as Blocks and the Inbox with its rail item; mockups for implementation and their place in this order follow. Calls and meetings come after the core works. Until the Inbox, a question from an agent while a Page is open shows only as "waiting" on its thread in the sidebar. Date cells hold days only (ADR-0242); the Inbox and tasks slice decides how a time is stored, as the wall clock or as an instant with its zone, as Notion does.
- Liquid's own texts in the person's language (ADR-0246).
- Before the first release, delete the pre-release migration of old Blocks and databases into Sections and Tables, with its tests; it promises no compatibility.
- Sources in Automations: a notification shows a formula over a Source column (ADR-0335).
- Charts and Calculation Blocks shown on other Pages through synchronized Views, as Tables are; it needs their data outside their Page's document, which needs a decision.
- Rows as Pages, and with Views on several Pages whether a row opens as a Page, once [D-115](docs/decisions/open-decisions.html#d-115) is decided.
- Left from the Tables concept (ADR-0244), as Excel's habits: cell ranges selected by drag or ⇧-arrows; ⌘C/⌘V as tab-separated text, so pasting into Excel and back works; pasted rows becoming rows, with more columns than fields adding fields whose kind each pasted column decides; ＋ adding a field at once, without asking for a kind, with a note that names the found kind and offers to change or rename it; the selection's fill handle continuing numbers and days; .xlsx and .csv import and export, formulas translated where Excel has the function; more field kinds (multi-select, person, URL, email, phone, status, created and edited time and by whom) and layouts (list, gallery, timeline).

#### M3b — Apps and agent actions

The open M3b items follow, in order.

1. The App worker's confinement on Linux and Windows comes with their Liquid clients (ADR-0339, ADR-0340).
2. Web-link Sources, read-only and loaded only when opened, in a built-in browser (ADR-0236), which also shows a pasted link's embed (ADR-0305).

Throughout, Liquid AI, the CLI/API, Apps and Meta-Harness integrations use the same Role, capability, mutation and History pipeline.

After M3b: agents annotate images and add new image versions as Media Blocks, never changing a file (ADR-0305), with `liq` media commands and a `liquid-media` skill.

After M3b: people write and edit App code in Liquid themselves, in an editor on the App's draft, and check it as agents do before applying it (ADR-0338).

**M3b DoD:** a user can prompt Liquid AI to build an interactive App over connected Block data, use it without build/deploy/CI knowledge, inspect or restore its versions through History, share it within the Workspace (waits for Roles for people, M3c) and allow an agent to invoke only selected App actions through the CLI/API.

#### M3c — Central sync, mobile and headless execution

- Central Sync Server with resumable star-topology exchange, merging with Automerge 3 (ADR-0238); a concurrent edit of one field shows both values, after an approved mockup.
- Authorized user devices sync complete Workspaces and continue offline from local replicas.
- Roles for people (ADR-0321); deleting for good across replicas, with retention rules and legal holds on the Sync Server (ADR-0323).
- Sync keeps a Database's reads within 500 fields and options, and a drawing's within its element and point caps, per page and in all, when replicas add them concurrently; loading fields in pages or asynchronously may replace the Database caps (ADR-0243, ADR-0306, ADR-0307). A View stored before tabs gets its tabs once, not on two devices at a time (ADR-0311).
- The phone client: annotating (ADR-0307), the Phone preview, long press for Block handles and focused surfaces (ADR-0312, ADR-0333).
- An optional headless replica receives only explicitly enabled Workspaces and exposes the same Role/mutation boundary to Automations, schedules and agents on its host while user devices are offline.
- Sync applies received actions through the same permissioned mutation/History pipeline. A merge that changes a Table or Page recalculates the Section values that read it (ADR-0315).
- Sync, headless replicas and Meta-Harness remain separate logical roles even when one hosted deployment co-locates them.
- Two replicas that apply different App drafts concurrently must not merge their code character by character; decide how before sync (ADR-0338).

**M3c DoD:** laptop, phone and an opted-in headless replica converge through the Sync Server; disconnecting any replica never blocks its local work; reconnection resumes without silent loss; a server agent can act only within its Workspace and Role.

#### M3d — Extension ecosystem and MCP adapters

- Versioned Block SDK and signed, sandboxed Block Registry for reusable community Block Types; no arbitrary third-party native code.
- MCP adapter maps external MCP capabilities to the same typed App actions and Role/capability boundary, with or without a visible App View.
- Import/export paths let integrations become Apps for users and compact CLI actions for agents without exposing MCP concepts in normal UX.

**M3d DoD:** an installed Block Registry package is isolated, upgradeable and responsive; an external MCP integration can be permissioned once, represented as an App or headless integration, and invoked through the same action contract from Liquid or an authorized agent.

## AgentPulse — last roadmap item

Low priority; scheduled after every other roadmap entry. Meta-Harness computes and stores AgentPulse v0 metrics — rework ratio, first-attempt success and cost-per-productive-outcome — and exposes them through its CLI/API. The formulas remain [D-010](docs/decisions/open-decisions.html#d-010).
