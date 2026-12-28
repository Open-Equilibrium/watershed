# Plan

Validate orchestration with technical teams first, then adopt the [integrated workspace](VISION.md). Follow the [MVP Git boundary](SECURITY.md#mvp-vcs-boundary), [testing gates](TESTING.md) and [performance policy](PERFORMANCE.md).

## Dependency follow-ups

- On the day T3 Code 0.1.18 is released, pin it after the contract tests, for Node 26.15.1 ([risk until then](SECURITY.md#meta-harness-agent-sessions)).
- Before Android Liquid builds, add keyring-core with platform stores.
- Before Windows or Linux Liquid shows agent threads, choose the system web engine for HTML renders there. They stay interactive pages under the same [isolation](SECURITY.md#liquid-html-renders) as on macOS, never pictures or a conversion to App CSS.
- Before Windows ARM64 or Android Liquid builds, provide clang in CI for aws-lc-sys.
- Before each product's first release, include third-party notices for SQLCipher, OpenSSL and linked Rust crates in every applicable bundle.

## T3 Code parity follow-ups

Follow ADR-0350 for Liquid's agent surface.

- **Browser.** For screen recording, choose between WebKit snapshots and ScreenCaptureKit with macOS Screen Recording permission.
- **Right panel.** The Devices tab.
- **Only Liquid's own scheduled tasks (ADR-0425).** Limit and label Scheduled tasks, thread routines, their Run now and an agent's next run, and add the text for a task Liquid cannot open. Leave tasks created directly in T3 alone when an agent is removed, with the approved dialog text, and when it [moves or gets another thread](docs/concept/V-Spec_MetaHarness.html#outside-tasks), with the [warning](docs/design/guidelines.md#patterns) before it. A change to the agent then reaches them only to cut their permissions.
- **Agents ask Liquid for their own routines (ADR-0429).** Build the [rule](docs/concept/V-Spec_MetaHarness.html#self-scheduling) and its [card](docs/design/guidelines.md#patterns), and add the rule with its accepted risk to SECURITY.md.
- **Neutral Chat notices for outside tasks (ADR-0428).** Detect changes to tasks Liquid does not manage for every agent, and show them as the [rule](docs/design/guidelines.md#patterns) says. Move [open reviews](docs/concept/V-Spec_MetaHarness.html#open-reviews) with the agent and record how each was closed. Build the confirmation on the new host and add its limits and accepted risk to SECURITY.md.
- **Routines across threads and hosts (ADR-0430).** Keep the Destination, check ID and creation time (API version 56), limit [routines without Full access](docs/concept/V-Spec_MetaHarness.html#restricted-routines) and report [missing ones](docs/concept/V-Spec_MetaHarness.html#missing-routines). Add the gap between T3's check and change to SECURITY.md.
- **Voice and files.** Add T3's microphone and speech models to composer and annotation editor. Database previews off macOS wait for that system's [Confinement](GLOSSARY.md#apps-and-extensions).
- **Workflows.** Live updates, a feed with references and linked threads, Needs you shortcuts, external edit warning and remaining Labs settings.
- **Scheduled tasks.** Filters and a signature while adding a routine, an existing thread as destination, and T3's age limit, duplicate and coalescing keys, gate script and task templates.
- **Remote transfer.** Measure it again now that a thread opens as a thread window, then decide on compression: before, it would have cut a typical hour from 1.28 MB to 0.34 MB, but 94 % of those bytes were opening one long thread and the first thread list, and it needs a dependency and leaves message sizes as a signal.
- **Link requests.** Answer an agent's request once the host it named is linked, instead of the person telling the agent.
- **Provider setup.** Pick a saved ChatGPT account, add agents of the ACP registry, remove or reinstall a CLI T3 manages, and reset a built-in provider. Edit an instance's binary path, launch arguments and environment variables, and a custom model's name and options. Offer T3's Turn off and Don't ask again beside an MCP server's sign-in in the Chat.
- **Import of an own `.codex` or `.claude` folder.** Take over copies only what Meta-Harness already holds. A real import needs a reader for instructions, skills and MCP servers (`config.toml`, `.claude.json`) with size and name checks that makes a proposal the person reviews and keeps secret environment and header values on the host. Until then the notice about an unused home names no MCP servers from `.claude.json`, which nothing reads.
- **Linear and Jira.** Connecting them from Liquid is a potential feature, not scheduled: Liquid already shows their issues once the agent host has access, for example set up through T3, and connecting needs typed tokens and a test account.
- **Chat.** Tools other than commands need their output through `orchestration.getTurnItem`, which T3 omits from the thread stream. HTML renders need links, images and `htmlPreviewWidth`.

## Review follow-ups

- **Turns T3 starts itself while a home moves.** A home moves only while no thread works on its instance, and calls through Meta-Harness wait for it. A turn T3 or another client of it starts within those milliseconds can still fail.
- **Pages that start again at once.** Raise the limit of 2,000 Blocks once writing many Blocks, whose parts are one change each, and its Undo are faster and a long change no longer holds the Workspace.

## Releases and updates

Build the [target](docs/concept/V-Spec_MetaHarness.html#updates) of ADR-0406 with its [mockup](docs/design/mockups/liquid-update-agent-hosts.html) in this order; 1 to 3 come before the first public Meta-Harness.

1. **Releases.** Protected workflow that writes the [release statement](docs/concept/V-Spec_MetaHarness.html#updates) for signing from the `release-file.json` of each package, a tool that writes a recovery notice from the last one and refuses to change its release key or drop a withdrawn version unless a person confirms it in words, the two public keys, Apple and Windows signing, `meta --version`, and each host's version on Settings › Agent hosts, with steps by hand for a host that is too old. Needs the maintainer's signing accounts and keys and [D-065](docs/decisions/open-decisions.html#d-065). Prove on real machines that a signed update keeps macOS folder permissions and what Windows says to it.
2. **`meta update`, `meta update <version>` and `meta update back`.** Paused until the first release is near. Needs 1. Decided: the service does the work and the command only asks it, so step 3 uses the same way; all three refuse agents, as in ADR-0377. In this order:
   - Name missing disk space before the download: archive, `unpacked`, its copy in `versions/`, and copies of both databases.
   - Fetch the release statement and the recovery notice, 64 KiB each at most, and the archive as a stream, over HTTPS from the built-in address into a private folder. Without the two keys, say that this build has none.
   - Unpack with `ReleaseStatement::unpack`, place the version, run its `meta --version`, then ask the service launcher to try it.
   - Add to SECURITY.md that newer signed versions are loaded, and the V-Spec's limit on freshness. Reword “so nothing was started” in `t3/left_behind.rs`, which uninstall also prints.
   - Only a real release can prove GitHub's addresses and redirects, and an update between two released versions.
   - In a second PR, going back by hand: it says that everything since the update is lost and asks for a confirmation. The command's name stands in one place.
3. **Update contract and Update all for agent hosts.** Meta-Harness in Update all, providers first; “Up to date” and Check for updates; the way there from a refused thread move. Needs 2.
4. **Liquid.** Link to the download page first, then Sparkle on macOS, restarting last. Needs 1 and the supply-chain check for Sparkle.
5. **Organizations.** A policy file only an administrator can write (off, or a mirror) and a release Liquid hands to a host without internet. Needs 3.

From the first public release, keep the previous API version working for one release, with tests. Once some releases went well, offer automatic updates per host, off by default.

## Order of work

Core features before platforms and sync (maintainer, 2026-12-25):

1. Finish the optimization round and what has been started. Deleting tests may lower coverage, but it stays above 85% (2026-12-28); that pull request also changes the baseline rule in [TESTING.md](TESTING.md).
2. **Everyday writing:** `@` for Pages, dates and agents in text (naming an agent opens a comment to it; closing that sends nothing), “Linked from”, favorites, spelling, callouts and an outline. Then **one tree in the Library:** Tables stand under their Page or in their Area beside Pages and Sources, and the sidebar's Tables section goes. Deleting a Page deletes the Tables under it, named in the question; removing a View never deletes a Table (changes ADR-0309).
3. **Inbox** with reminders and Tide's tab, after the maintainer's discussion of both.
4. **The rest of daily use:** PDF export, web embeds, dates with a time of day, Created and Last edited, what is left of T3's interface, and the decision how Apps are drawn. Everything missing except dictation, Excel, sync and the phone comes before other platforms.
5. **Stability:** the maintainer uses Liquid daily for one to two weeks; only what disturbs is fixed.
6. **Linux**, the maintainer's main system. Until then judge every engine and dependency by Linux, Windows and Android first. Its stabilization phase includes [Excel](#after-m3a).
7. **Sync** with the Person field, then Windows and Android.

## Milestones

### M2 — Meta-Harness MVP

Complete the [headless service](docs/concept/V-Spec_MetaHarness.html) independently of Liquid.

- Complete registry, routing, task and attention state, triggers, event/transcript streams, artifact/log/handoff indexing and queries, configuration proposals and revert for Liquid and BYOA. In `meta`, enter a secret an agent asks for, revert a turn and schedule a task without a persistent agent.
- With accounts, add Can use/Can edit profile sharing, direct or encrypted relay links and offline moves via sync. Until then retain Tailscale and T3 handoff between responding hosts.
- Address cross-volume Windows uninstall and concurrent install/uninstall on one prefix. Verify Windows ACP shutdown with the service. Provide ACP registration without editing T3 settings manually.
- Exercise a scheduled news feed updating a Liquid database Page under its Role's approval policy.

**Done when** one client monitors, steers and configures two different local CLI agents through one session/event model over both API transports. Reject cross-host process ownership. Resolve shared configuration without duplicate per-agent directories and require approval and audit for sensitive changes. Exercise start, message, read, steer and stop of another harness's subagent across hosts through [orchestration](docs/concept/V-Spec_MetaHarness.html#orchestration).

### M3 — Liquid (staged standalone workspace product)

Keep Liquid useful offline without agents or a hosted service. Prove reversible [Workspace actions](docs/concept/V-Spec_Liquid.html#history) before sync and extensions. Track [#62](https://github.com/Open-Equilibrium/watershed/issues/62), [#63](https://github.com/Open-Equilibrium/watershed/issues/63) and [#65](https://github.com/Open-Equilibrium/watershed/issues/65). Human chat and calendar follow Release 1.

#### Liquid agent surface — early slice

- Clarify Diff coverage using T3 wording. Show remote stream end reasons (ADR-0327). Android follows host links.
- Finish the [Liquid look](docs/design/mockups/liquid-look.html). Collapse review into the Page end margin. Supply old values for strikethrough and Page-wide notifications for review counts and Edited after Automation or remote edits. Allow window dragging during dialogs and overlays.
- [Git](docs/design/mockups/liquid-git-where-it-applies.html) review requests and assignments need the Inbox. Branch display after git init awaits T3 (0.1.17 contract). Scope threads and profiles by Workspace (ADR-0366).
- **Left from GitHub Sources (ADR-0363).** Ask T3 for what its 0.1.17 lists lack: PR assignees, reviewers, milestone, comments, changed files, merge time, sort and head repository (to skip fork PRs in Branches); issue milestones and linked PRs; branch date, author and ahead/behind (Updated, By, Behind | Ahead; Yours, Active, Stale tabs); rate-limit reset time; repository visibility. Then: clone-folder browsing on the host, column-header keys (⏎ sorts, ⌥↓ menu), “Refreshing…” without a spinner under Reduce motion, Charts and formulas over Source lists, `@` in Page text listing Pages and View tabs, and keeping View tab links live when a host edit of the instruction or skill is taken over (today they become GitHub addresses).
- **Capabilities.** Show scripts and MCP servers on Pages only through synced Views. Add memory Pages, `{{name}}` parameters (with GitHub Sources' `repository` and `default_branch` values), MCP secrets, held agent Page edits as for code, non-ASCII instructions once titles allow and per-host live requests for offscreen and cross-device status.
- **Left from Capability sets.** Say beside a host without sets how many of its threads lose their own changes at its first Apply; its answer about sets does not tell yet. Import prompts from Codex and Claude Code, showing “from Codex” or “from Claude Code” on the skill. CLIs and environment in a set, single tools of servers that sign in with OAuth (T3 would have to filter them), and catalog entries for providers beyond Claude Code and Codex; T3 has no thread override for CLIs, environment or a scheduled task without a thread. List unused CLIs linking to Sources or Files. Check Claude Code's user-level AGENTS.md support before replacing CLAUDE.md. Override system instructions only where supported.
- **Left from the Conversation Block.** Conversations among people; a template that brings a Conversation ([mockup](docs/design/mockups/liquid-app-concept.html)).
- Measure typing to settle in a 256 KiB Capabilities Code Block, SetCodeText, tree reload, host check and apply per following host ([report only](PERFORMANCE.md#liquid)).

#### M3a — Local Workspace foundation

**Done when** offline users can create and navigate Pages and Sources, act on a blank Page, edit, connect and reuse Blocks in synchronized Views, arrange responsively, assign Roles, run an Automation and recover deletion cascades through History.

#### After M3a

- Bring Linux, Windows and Android clients with native keystores, Windows and Android Automerge CI, desktop folder selection, link clipboard readers, the `liquid` link scheme and native PDF rendering (Windows.Data.Pdf, Android PdfRenderer, Linux choice pending).
- Before Linux, Windows or Android builds, name the serif face that draws Chinese in slides and sheets there; macOS uses its own Songti.
- Before Linux or Windows Liquid clients ship, handle compositions started over a selection: their Flutter engines report a plain insertion, so the selected text would stay.
- **Left from tabs (ADR-0368).** Mock up and sequence side-by-side splits, Tide's tab and the Inbox rail entry. Until Inbox, offscreen agent questions show Waiting. Decide wall time versus zoned instant for tasks. Calls and meetings follow core functionality.
- Consider `MallocLargeCache=0` for the Mac app: macOS keeps large freed blocks, so opening and packing big Tables can leave over 1 GB in use. It is not in Apple's manual. Check drawing first, and that it holds at a start by link, as login item and after an update, but does not reach child processes.
- Localize Liquid text. Remove pre-release Block/database migration and its tests before release.
- Automations, after Fill (ADR-0387): choose the Local model, its runtime and the least memory, then add its process without network, its download with the file check, and a trial on at least 100 real rows; until then the app hides the feature. Then rows from an incoming webhook, after its own security review and with a decision on who checks rows where no Local model runs.
- Add Automation notifications using Source column formulas. Decide cross-Page storage for synchronized Chart and Calculation Views.
- Left from the Tables concept (ADR-0244), next: more field kinds (person, status, created and edited time and by whom) and layouts (list, gallery, timeline).
- **Excel, in the Linux stabilization phase:** .xlsx import and export, formulas translated where Excel has the function, and URL, Email and Phone cells clickable. The decided rules and what is built stay.

- **Left from assigning rows (ADR-0375, [mockup](docs/design/mockups/liquid-rows-and-agents.html)).** A row’s Page going along in the message.
- **Left from “Move to…” (ADR-0404).** Selecting several rows in a Table or Board; core, dialog and `liq row move` already take several.
- **Left from comments (ADR-0385).** Naming agents on other agent hosts, once their threads have Workspace access.
- **Decided, to build.** Select options stored by themselves from the first write, older values readable (ADR-0388), [imports in doubt](docs/concept/V-Spec_Liquid.html#import-doubt) (ADR-0426; the .xlsx parts with Excel) and [versions Liquid no longer reads](docs/concept/V-Spec_Liquid.html#history) (ADR-0427).
- **From the first public release on.** Meta-Harness then also accepts the API version before its own (ADR-0406): decide whether a tied thread may move to such a host ([Moves](SECURITY.md#device-calls)).

#### M3b — Apps and agent actions

1. Confine workers with Linux and Windows clients.
2. Load read-only web Sources and pasted embeds on demand in the built-in browser.

**Done when** Liquid AI builds an interactive App over connected data without user build or deployment work. Users can inspect and restore versions, permit selected CLI/API actions and share within a Workspace once M3c adds human Roles. All paths share permission, mutation and History checks.

Before an App can show a picture a person chose in its file field, decide how to isolate the image decoder, which today runs in Liquid's own process.

Build Korean line breaks and Tab scrolling as in Chromium. Take over the prototype of structural animations only once its stability and performance checks pass (ADR-0431).

App CSS leaves out, until Apps ask for it: `background`, `text-decoration` and `vertical-align` in `::first-line`, insets in `animation-timeline: view()`, custom properties that change in `@keyframes`, `@media` and `@font-face` in the `<style>` of an SVG file, movement of an SVG file in `url()`, breaking one long `<ruby>` between two lines, `<bdo>` and `bidi-override`, vertical tables, columns and text fields, `vertical-lr` and `sideways-*` text, `list-style-image`, `shape-outside`, `text-emphasis`, `text-combine-upright`, MathML, conditions on `@import`, splitting a table, flex or grid box between columns, dates in time zones other than the person's and UTC, `aspect-ratio: auto <ratio>`, `%` next to lengths inside `abs()`, `mod()`, `round()` and `hypot()`, and in fonts default variation sequences and own left side bearings. App render waits on Linux and Windows for their clients.

After M3b add agent annotations and image versions as Media Blocks without changing originals (`liq` commands and `liquid-media` skill), plus in-app human draft editing with the same checks.

#### M3c — Central sync, mobile and headless execution

- Implement [resumable sync](docs/concept/V-Spec_Liquid.html#sync), human Roles and server retention and legal holds for purge. Show both concurrent field values after mockup approval. Decide how to keep concurrently applied App versions intact before sync.
- Decide before sync how both objects stay when two devices make the same ID, which leaves one: a capability set with its Area's ID, sets and Code documents with given IDs, one new file path in an App, an agent's Role or grant entry.
- When a device takes in changes, mark each row's Page again by the Blocks it holds, with its search entries and Table Views: one device may take its own first write back while another writes on the Page.
- Before sync, keep the text after the caret single when two devices paste code into the middle of the same Section at once; each paste moves that text to a new Block.
- Enforce read limits across concurrent additions (500 fields/options or paged/async reads, drawing element and point caps per page and overall). Recalculate affected Section values on Table/Page merges through the shared mutation and History path.
- Settle the format of an Action's record before the first sync, as every device then keeps and sends it: one typed character takes 597 bytes and one Cell 616, of which 125 repeat the document and change already named (`heads` beside `changes`); an import of 5,000 Pages takes 1.37 MB, 0.58 MB of it that repeat.
- Give each device a reserve of row numbers from the Sync Server, which learns neither prefix nor rows, and number a row added without one once the device is online (ADR-0386). The data needs no change.
- **A row moved on two devices at once (ADR-0404).** Each place a row left stores its pointer, the matching and, on the target row, the Page and the ID; the merge needs this rule:
  - *Which move wins:* the pointer at the place the Page's ID derives from decides, by Automerge's pick among the two values, the same on every device. The pointers of all other places follow it, whatever a merge picked there.
  - *The other target row* lives only while the deciding pointer names it, which is checked where rows are read; so ID and Page stand on one row. It counts as moved to the winner: links to it resolve, and its move stays in History. Each of its values that the winning row lacks or holds differently goes once into the list at the top of the Page, headed by its Table's name.
  - *Its Page:* both rows name the same document, so text and comments merge by themselves. If the losing move left comments and versions behind, the Page it made stays as a closed Page; if the winning one did, the old Page is closed and the losing row's later text stays in it.
  - *An edit of the old row meanwhile* is carried over by the stored matching if the target's cell has not changed since, and goes into the list otherwise. A row deleted on one device and moved on the other lives.
  - Test with the random model in `moved_rows`, on two replicas that merge.
- With Area keys, a move into another Area stores the Page anew under that Area's key (ADR-0404).
- After a merge, two Capabilities with the same name must not silently drop one from the export to hosts or let a set switch on the wrong one. Proposal: send neither, apply the rest and show it on both.
- Add phone annotation, Phone preview, long-press handles, focused editing, and touch selection handles, magnifier and iOS cursor dragging in the [line field](GLOSSARY.md#pages-and-navigation).

**Done when** full laptop, phone and explicitly opted-in headless replicas converge through the Sync Server, work independently offline and resume without silent loss. Server agents stay within Workspace and Role. Co-location preserves the [separate responsibilities](VISION.md#topology-and-ownership-invariants).

#### M3d — Extension ecosystem and MCP adapters

Ship a versioned Block SDK and signed, sandboxed Registry excluding arbitrary native code. Map MCP imports and exports to permissioned typed App actions, with optional Views and compact CLI access.

**Done when** installed packages are isolated, upgradeable and responsive, and users can authorize an integration once and invoke the same actions from Liquid or an authorized agent without MCP knowledge.

## AgentPulse — last roadmap item

After all other work, decide [v0 formulas](docs/decisions/open-decisions.html#d-010), compute and store [AgentPulse](GLOSSARY.md#roles--layers) in Meta-Harness and expose it through the CLI/API.
