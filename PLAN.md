# Plan

Validate orchestration with technical teams first, then adopt the [integrated workspace](VISION.md). Follow the [MVP Git boundary](SECURITY.md#mvp-vcs-boundary), [testing gates](TESTING.md) and [performance policy](PERFORMANCE.md).

## Dependency follow-ups

- Before Linux, Windows or Android Liquid builds, use supported OpenSSL for SQLCipher. Before Windows or Android, lock native_toolchain_rust ≥1.1.1. Before Android, add keyring-core with platform stores.
- Before Windows ARM64 or Android Liquid builds, provide clang in CI for aws-lc-sys. Adopt AWS-LC ≥5.13 when vendored.
- Before each product's first release, include third-party notices for SQLCipher, OpenSSL and linked Rust crates in every applicable bundle.

## T3 Code parity follow-ups

Follow ADR-0350 for Liquid's agent surface.

- **Browser.** For screen recording, choose between WebKit snapshots and ScreenCaptureKit with macOS Screen Recording permission. Server tabs need downloads, file choosers, popups, sign-in dialogs, load failure pages, keyboard selection, floating preview on panel close and moves between hosts.
- **Voice and files.** Add T3's microphone and speech models to composer and annotation editor. Resolve [Office previews](docs/decisions/open-decisions.html#d-123).
- **Workflows.** Live updates, a feed with references and linked threads, Needs you shortcuts, external edit warning and remaining Labs settings.
- **Usage.** Environment/provider filters, Day/Hour table, model dialog, type/speed shares, custom model prices, reset credits, ChatGPT shared usage, partial-scan notice and remembered tab/window.
- **Sidebar.** Supply issue, subagent, terminal, provider and Woke badges plus model and handoff hover details through Meta-Harness. Add linked issues and PRs in the right panel, Guest Request and Plan Ready labels, multi-select, Turn into project, Filter by project, Find in thread, New thread on a branch, Auto-settle and thread groups (0.1.16 beta).
- **Composer.** Queued messages need their images, source and order from Meta-Harness, and stashing one while it is edited needs to know its attachments. The stash leaves review comments and Browser annotations in the composer.
- **Chat.** Provider setup banners need installation, authentication and setup fields through service and bridge. Expand Tool calls with rows and show Worked for. HTML renders need links, images and `htmlPreviewWidth`. Defer Markdown Mermaid while HTML renders suffice and merman requires unmaintained fonts.

## Review follow-ups

- **Agent moves.** Address retries that wait for restart, lost edits during adoption, leftover routines and memory on failed adoption, partially replaced memory on failed import and reopening listed memory files by path.
- **Pairing (ADR-0325).** Make `meta host add ADDRESS` read the code at a prompt or from stdin and remove the code argument. See the [implementation gap](SECURITY.md#pairing-and-revocation).
- **Meta-Harness.** Distinguish a failed follow from a failed launch.
- **Liquid.** Report failed WAL truncation on purge. Preserve depth limits across charts over calculations, recover interrupted first opens between key and database creation, avoid overwriting unreadable `threads.json` and preserve linked rows on filter or Automation resave.
- Agent grants and Proposals name the agent host of their thread, so a card shows only on the thread that asked; today only the thread ID is compared.
- Read a Table cell again before a Link change writes it; today a Link added elsewhere in between is lost.
- Keep a prompt from a repository menu or an open pull request page, and the drafts of a repository peek, with the thread and host they were started on; today they can end up in the composer or draft open afterwards. Nothing is sent.

## Milestones

### M2 — Meta-Harness MVP

Complete the [headless service](docs/concept/V-Spec_MetaHarness.html) independently of Liquid.

- Finish CLI run, session, schedule and metrics commands. Complete registry, routing, task and attention state, triggers, event/transcript streams, artifact/log/handoff indexing and queries, configuration proposals, harness approval and question responses and revert for Liquid and BYOA.
- With accounts, add Can use/Can edit profile sharing, direct or encrypted relay links and offline moves via sync. Until then retain Tailscale and T3 handoff between responding hosts.
- Address cross-volume Windows uninstall, children escaping T3's process group and concurrent install/uninstall on one prefix. Verify Windows ACP shutdown with the service. Provide ACP registration without editing T3 settings manually.
- Exercise a scheduled news feed updating a Liquid database Page under its Role's approval policy.

**Done when** one client monitors, steers and configures two different local CLI agents through one session/event model over both API transports. Reject cross-host process ownership. Resolve shared configuration without duplicate per-agent directories and require approval and audit for sensitive changes. Exercise start, message, read, steer and stop of another harness's subagent across hosts through [orchestration](docs/concept/V-Spec_MetaHarness.html#orchestration).

### M3 — Liquid (staged standalone workspace product)

Keep Liquid useful offline without agents or a hosted service. Prove reversible [Workspace actions](docs/concept/V-Spec_Liquid.html#history) before sync and extensions. Track [#62](https://github.com/Open-Equilibrium/watershed/issues/62), [#63](https://github.com/Open-Equilibrium/watershed/issues/63) and [#65](https://github.com/Open-Equilibrium/watershed/issues/65). Human chat and calendar follow Release 1.

#### Liquid agent surface — early slice

- Clarify Diff coverage using T3 wording. Show remote stream end reasons (ADR-0327). Android follows host links.
- Finish the [Liquid look](docs/design/mockups/liquid-look.html). Collapse review into the Page end margin. Supply old values for strikethrough and Page-wide notifications for review counts and Edited after Automation or remote edits. Allow window dragging during dialogs and overlays.
- [Git](docs/design/mockups/liquid-git-where-it-applies.html) review requests and assignments need the Inbox. Branch display after git init awaits T3 (0.1.17 contract). Scope threads and profiles by Workspace (ADR-0366).
- **Left from GitHub Sources (ADR-0363).** Ask T3 for what its 0.1.17 lists lack: PR assignees, reviewers, milestone, comments, changed files, merge time, sort and head repository (to skip fork PRs in Branches); issue milestones and linked PRs; branch date, author and ahead/behind (Updated, By, Behind | Ahead; Yours, Active, Stale tabs); rate-limit reset time; repository visibility. Then: clone-folder browsing on the host, column-header keys (⏎ sorts, ⌥↓ menu), “Refreshing…” without a spinner under Reduce motion, Charts and formulas over Source lists, `@` in Page text listing Pages and View tabs, and keeping View tab links live when a host edit of the instruction or skill is taken over (today they become GitHub addresses).
- **Capabilities.** Show scripts and MCP servers on Pages only through synced Views. Add memory Pages, `{{name}}` parameters (with GitHub Sources' `repository` and `default_branch` values), MCP secrets and tool lists, held agent Page edits as for code, non-ASCII instructions once titles allow and per-host live requests for offscreen and cross-device status.
- **Next: Capability sets of the first import.** A first import takes over the host's sets with their ids, names, entries and Default, and keeps threads' own changes. Then drop the warning on the first-open page.
- **Left from Capability sets.** Import prompts from Codex and Claude Code, showing “from Codex” or “from Claude Code” on the skill. CLIs and environment in a set, the tool list of URL servers, and catalog entries for providers beyond Claude Code and Codex; T3 has no thread override for CLIs, environment or a scheduled task without a thread. List unused CLIs linking to Sources or Files. Check Claude Code's user-level AGENTS.md support before replacing CLAUDE.md. Override system instructions only where supported.
- **Next, in this order.** Choose the single tools of an MCP server per set: all, read only as the server marks them, or a fixed list; Meta-Harness hides the other tools and refuses their calls. Then the Chat Block: an agent thread as a Block on a Page ([mockup](docs/design/mockups/liquid-app-concept.html)).
- Measure typing to settle in a 256 KiB Capabilities Code Block, SetCodeText, tree reload, host check and apply per following host ([report only](PERFORMANCE.md#liquid)).

#### M3a — Local Workspace foundation

Repeat the Section typing spike on a real Mac, including previously passing cases, Return after Space conversion, Shift-arrow selection, Up into an empty Paragraph and full caret height.

**Done when** offline users can create and navigate Pages and Sources, act on a blank Page, edit, connect and reuse Blocks in synchronized Views, arrange responsively, assign Roles, run an Automation and recover deletion cascades through History.

#### After M3a

- Bring Linux, Windows and Android clients with native keystores, Windows and Android Automerge CI, desktop folder selection, link clipboard readers and native PDF rendering (Windows.Data.Pdf, Android PdfRenderer, Linux choice pending).
- Start with Page tabs opening new Pages separately and joined to the Page card. Mock up and sequence splits, Tide's tab and Inbox rail entry. Until Inbox, offscreen agent questions show Waiting. Decide wall time versus zoned instant for tasks. Calls and meetings follow core functionality.
- Localize Liquid text. Remove pre-release Block/database migration and its tests before release.
- Add Automation notifications using Source column formulas. Decide cross-Page storage for synchronized Chart and Calculation Views and [row Pages](docs/decisions/open-decisions.html#d-115) across Views.
- Left from the Tables concept (ADR-0244), as Excel's habits: cell ranges selected by drag or ⇧-arrows; ⌘C/⌘V as tab-separated text, so pasting into Excel and back works; pasted rows becoming rows, with more columns than fields adding fields whose kind each pasted column decides; ＋ adding a field at once, without asking for a kind, with a note that names the found kind and offers to change or rename it; the selection's fill handle continuing numbers and days; .xlsx and .csv import and export, formulas translated where Excel has the function; more field kinds (multi-select, person, URL, email, phone, status, created and edited time and by whom) and layouts (list, gallery, timeline).

#### M3b — Apps and agent actions

1. Confine workers with Linux and Windows clients.
2. Load read-only web Sources and pasted embeds on demand in the built-in browser.

**Done when** Liquid AI builds an interactive App over connected data without user build or deployment work. Users can inspect and restore versions, permit selected CLI/API actions and share within a Workspace once M3c adds human Roles. All paths share permission, mutation and History checks.

After M3b add agent annotations and image versions as Media Blocks without changing originals (`liq` commands and `liquid-media` skill), plus in-app human draft editing with the same checks.

#### M3c — Central sync, mobile and headless execution

- Implement [resumable sync](docs/concept/V-Spec_Liquid.html#sync), human Roles and server retention and legal holds for purge. Show both concurrent field values after mockup approval. Decide how to keep concurrently applied App versions intact before sync.
- Enforce read limits across concurrent additions (500 fields/options or paged/async reads, drawing element and point caps per page and overall). Initialize pre-tab Views once across devices. Recalculate affected Section values on Table/Page merges through the shared mutation and History path.
- After a merge, two Capabilities with the same name must not silently drop one from the export to hosts or let a set switch on the wrong one. Proposal: send neither, apply the rest and show it on both.
- Add phone annotation, Phone preview, long-press handles and focused editing.

**Done when** full laptop, phone and explicitly opted-in headless replicas converge through the Sync Server, work independently offline and resume without silent loss. Server agents stay within Workspace and Role. Co-location preserves the [separate responsibilities](VISION.md#topology-and-ownership-invariants).

#### M3d — Extension ecosystem and MCP adapters

Ship a versioned Block SDK and signed, sandboxed Registry excluding arbitrary native code. Map MCP imports and exports to permissioned typed App actions, with optional Views and compact CLI access.

**Done when** installed packages are isolated, upgradeable and responsive, and users can authorize an integration once and invoke the same actions from Liquid or an authorized agent without MCP knowledge.

## AgentPulse — last roadmap item

After all other work, decide [v0 formulas](docs/decisions/open-decisions.html#d-010), compute and store [AgentPulse](GLOSSARY.md#roles--layers) in Meta-Harness and expose it through the CLI/API.
