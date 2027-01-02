# Plan

Validate orchestration with technical teams first, then adopt the [integrated workspace](VISION.md). Follow the [MVP Git boundary](SECURITY.md#mvp-vcs-boundary), [testing gates](TESTING.md) and [performance policy](PERFORMANCE.md).

## Dependency follow-ups

- Before Android Liquid builds, add keyring-core with platform stores.
- Choose the web engine for HTML renders and other web views on Windows. Until then Liquid names the gap there. Renders stay interactive pages under the same [isolation](SECURITY.md#liquid-html-renders) as on macOS, never pictures or a conversion to App CSS.
- Before Windows ARM64 or Android Liquid builds, provide clang in CI for aws-lc-sys.
- Before each product's first release, include third-party notices for SQLCipher, OpenSSL and linked Rust crates in every applicable bundle.

## T3 Code parity follow-ups

- Verify host isolation across separate operator accounts, including services and access channels. Exercise revocation and missing approvals across Liquid, `liq`, device calls and Automations on those hosts. Check the mode and dispatch atomically when T3 supports it. Verify restart recovery for outstanding receipts.

Follow ADR-0350 for Liquid's agent surface.

- **Right panel.** The Devices tab.
- **Voice and files.** Add T3's microphone and speech models to the composer. Add database previews to Windows with its [Confinement](GLOSSARY.md#apps-and-extensions).
- **Workflows.** Live updates, a feed with references and linked threads, Needs you shortcuts, external edit warning and remaining Labs settings.
- **Automations at a time or on a webhook.** Filters and a signature while adding a persistent agent's Automation, an existing thread as destination, and T3's age limit, duplicate and coalescing keys and gate script.
- **Remote transfer.** Measure it again now that a thread opens as a thread window, then decide on compression: before, it would have cut a typical hour from 1.28 MB to 0.34 MB, but 94 % of those bytes were opening one long thread and the first thread list, and it needs a dependency and leaves message sizes as a signal.
- **Link requests.** Answer an agent's request once the host it named is linked, instead of the person telling the agent.
- **Provider setup.** Pick a saved ChatGPT account, add agents of the ACP registry, remove or reinstall a CLI T3 manages, and reset a built-in provider. Edit an instance's binary path, launch arguments and environment variables, and a custom model's name and options. Offer T3's Turn off and Don't ask again beside an MCP server's sign-in in the Chat.
- **Linear and Jira.** Connecting them from Liquid is a potential feature, not scheduled: Liquid already shows their issues once the agent host has access, for example set up through T3, and connecting needs typed tokens and a test account.
- **Chat.** Tools other than commands need their output through `orchestration.getTurnItem`, which T3 omits from the thread stream. HTML renders need links, images and `htmlPreviewWidth`.

## Review follow-ups

- **Turns T3 starts itself while a home moves.** A home moves only while no thread works on its instance, and calls through Meta-Harness wait for it. A turn T3 or another client of it starts within those milliseconds can still fail.

## Releases and updates

Build the [target](docs/concept/V-Spec_MetaHarness.html#updates) of ADR-0406 with its [mockup](docs/design/mockups/liquid-update-agent-hosts.html) in this order; 1 to 3 come before the first public Meta-Harness.

1. **Releases.** Protected workflow that writes the [release statement](docs/concept/V-Spec_MetaHarness.html#updates) for signing from the `release-file.json` of each package, a tool that writes a recovery notice from the last one and refuses to change its release key or drop a withdrawn version unless a person confirms it in words, the two public keys, Apple and Windows signing, and each host's version on Settings › Agent hosts, with steps by hand for a host that is too old. Needs the maintainer's signing accounts and keys and [D-065](docs/decisions/open-decisions.html#d-065). Prove on real machines that a signed update keeps macOS folder permissions and what Windows says to it.
2. **First real update.** `meta update` is built and proven with test keys. Needs 1. Prove GitHub's addresses and redirects, and an update between two released versions, on macOS, Linux and Windows.
3. **Update contract and Update all for agent hosts.** Meta-Harness in Update all, providers first; “Up to date” and Check for updates; the way there from a refused thread move. Needs 2.
4. **Liquid.** Link to the download page first, then Sparkle on macOS, restarting last. Needs 1 and the supply-chain check for Sparkle.
5. **Organizations.** A policy file only an administrator can write (off, or a mirror) and a release Liquid hands to a host without internet. Needs 3.

From the first public release, keep the previous API version working for one release, with tests. Once some releases went well, offer automatic updates per host, off by default.

## Order of work

Core features before sync and further platforms, with a first Linux app early (maintainer, 2026-12-25 and 2026-12-30). Approval dates in this plan and its mockups are in the maintainer's time zone.

1. Finish the optimization round and what has been started. Deleting tests may lower coverage, but it stays above 85% (2026-12-28); that pull request also changes the baseline rule in [TESTING.md](TESTING.md).
2. **First Linux app** ([what it has](liquid/README.md#linux)), tried on the maintainer's laptop. Judge every engine and dependency by Linux, Windows and Android first.
3. **Everyday writing** (approved 2026-12-26).
   - [Spelling](docs/design/guidelines.md#patterns) on Windows and Android using their system checkers, one PR per system. Keep Android off by default and verify whether it keeps text on the device.
4. **Threads, Tide and Inbox** in this order (approved 2027-01-02):
   1. Compare about 30 real tasks through Tide and in a plain thread, by quality and tokens. Build nothing below before its result.
   2. Threads: the picker with Tide, agents and models, questions, the result with evidence tabs, overview and graph; with it the end of agent memory.
   3. Tide on a Page: its tab, the card with steps, the live mark.
   4. Inbox across all Workspaces: questions, failures, merges, reminders.
   5. Quick capture: text first, then dictation.
   6. After Sync: the shared space; then mail and calendar as a topic of their own.

   The Inbox has a count in the rail (approved 2026-12-25). It is the one place for everything that waits for the person, with the card for what an agent asks (ADR-0461) and the words Needs you; failed Automations and Workflow questions join it, and their own lists only link there (approved 2027-01-02). Everything comes in, and the person filters and sorts with own views; only the ready-made view Needs you sets the count. Every item says why it is there. AI proposes and never hides anything. Mail and calendar follow later; AI reads mail only after it is switched on for that account (approved 2027-01-02). Redraw the mockups after the discussion; it is laid out like the thread list, with the same functions. Its views are chips, with sorting and filters; My threads is one of them. The answer to a mail has formatting and attached files, and only the Light seam marks an AI draft. Each view remembers its sorting; kind is a filter, not a sorting (approved 2027-01-02). There is one Inbox for all Workspaces (approved 2027-01-02): each entry stays in its Workspace and is only shown together on the device, Tide mixes no contents of different Workspaces, and a person filters by Workspace or mutes one. So Liquid reads entries of Workspaces that are not open; design its security and stored form first. Each entry carries a small sign and the name of its Workspace; with only one Workspace neither shows. Answering happens in the Inbox, and only opening the Page behind an entry switches the Workspace. The Inbox stands directly below the Liquid logo and above Library (approved 2027-01-02). The active settings of a view (Workspace, condition, kind, sorting) stand below the views; a change holds at once and leaves the saved view as it is, with Reset and Save. What sets the Inbox apart from the Workspace: the line below it in the rail, no Workspace name, sidebar or tabs while it is open, and “Workspace: All”. The one search field (⌘K) changes with the place: in the Inbox it is “Search Inbox” over the entries of all Workspaces, elsewhere “Search, run or ask”.
   - Order: what blocks work, what is due today, then what waits longest; no AI ranking. Fixed templates per kind: the model fills in text, Liquid computes the evidence. A video shows before and after of a visible change; for strategy or architecture only on request. Its history says what can still be changed. Swiping comes later and only for what can be undone (approved 2027-01-02).
   - `@` shows before sending what the agent may not read, as information only (approved 2026-12-25).
5. **The rest of daily use** (approved 2026-12-26) with web embeds and the App engine, and what is left of T3's interface. Everything missing except sync and the phone comes before Windows and Android.
   - [Page printing](docs/concept/V-Spec_Liquid.html#page-printing) on Windows and Android.
   - [Web embeds](SECURITY.md#web-embeds): the Windows and Android engines. On Linux check scrolling, Orca and a real sign-in on hardware. Revisit uploads when the chooser can name the receiving frame and later navigation when WebKitGTK identifies the target frame. Decide whether to support older system engines.
   - Hide a View tab's groups by a condition on the linked row, such as finished Sprints (approved 2026-12-24).
6. **Stability:** the maintainer uses Liquid daily for one to two weeks; only what disturbs is fixed.
7. **Linux stabilization**, the maintainer's main system.
8. **Sync** with the Person field, then Windows and Android.

**Before the Linux stabilization, position open:** [Script Block](docs/design/mockups/liquid-script-block.html) (approved 2026-12-26) and the Automation step “Run script”: bind the Block to App drafts, versions and restore; check linked inputs and results in the confined worker; editor, manual run and temporary result; Apply through the host's rights with Undo; then the Automation step.

## Milestones

### M2 — Meta-Harness MVP

Complete the [headless service](docs/concept/V-Spec_MetaHarness.html) independently of Liquid.

- Complete registry, routing, task and attention state, triggers, event/transcript streams, artifact/log/handoff indexing and queries, configuration proposals and revert for Liquid and BYOA. In `meta`, enter a secret an agent asks for, revert a turn and schedule a task without a persistent agent.
- With accounts, add Can use/Can edit profile sharing, direct or encrypted relay links and offline moves via sync. Until then retain Tailscale and T3 handoff between responding hosts.
- Address cross-volume Windows uninstall and concurrent install/uninstall on one prefix. Verify Windows ACP shutdown with the service. Provide ACP registration without editing T3 settings manually.

**Done when** one client monitors, steers and configures two different local CLI agents through one session/event model over both API transports. Reject cross-host process ownership. Resolve shared configuration without duplicate per-agent directories and require approval and audit for sensitive changes. Exercise start, message, read, steer and stop of another harness's subagent across hosts through [orchestration](docs/concept/V-Spec_MetaHarness.html#orchestration).

### M3 — Liquid (staged standalone workspace product)

Keep Liquid useful offline without agents or a hosted service. Prove reversible [Workspace actions](docs/concept/V-Spec_Liquid.html#history) before sync and extensions. Track [#62](https://github.com/Open-Equilibrium/watershed/issues/62), [#63](https://github.com/Open-Equilibrium/watershed/issues/63) and [#65](https://github.com/Open-Equilibrium/watershed/issues/65). Human chat and calendar follow Release 1.

#### Liquid agent surface — early slice

- **Tide** (approved 2026-12-15 and 2027-01-02, [ADR-0477](docs/adr/ADR-LOG.md)). Draw it anew first. Before building the path through Tide, compare about 30 real tasks in a plain thread and through Tide by result, tokens, time and wrong targets; if Tide is worse, do not build it that way.
  - *Where:* a chat with Tide on a Page (⌘L), in object menus and on a selection, with the icon “Phase” and a name the person can change. Messages lists every conversation with its origin (icon and title), pins, search and times. A chat without a project or context is Tide's; direct chats with persistent agents stay.
  - *Which thread a message reaches:* a reply or card, its thread; an open Page or Block, its conversation; otherwise a small model proposes, in doubt a new thread. The target always shows at the composer and one click changes it.
  - *How it works:* a good model starts and hands parts to cheaper ones, without a router for difficulty; several agents only for work that splits. A new task gets a new thread, then old tool output goes, and summarizing comes last, as far as the harness allows. The person sees the conversation, not what the model gets as context.
  - *What it shows:* an activity card in plain words instead of command names, folded by an answer or question. While Tide works it shows the last five steps, each leading to its place on the Page; afterwards it is the quiet line “Worked for 2 min”. On the Page a mark with Tide's name shows where it writes, and a finished Block gets the Light seam. Follow scrolls along until the person scrolls or writes. Tide changes nothing in the Block the person is writing in (approved 2027-01-02). A question is a fixed card that stays in the transcript and is open exactly once in the Inbox. Every question also offers “Type something”. Tide picks its own reactions.
  - *Thread:* the one name for everything an agent works on, also in the overview, the graph and the Inbox; Task stays free for what people have to do in their Tables (approved 2027-01-02). Tide opens one only when work goes on in the background; a quick answer stays a chat message. Thread cards in the chat and the thread graph are approved in principle (2027-01-02).
  - *Thread list* (approved 2027-01-02): list at the left, content at the right, working like T3's thread list. ＋ above it always starts a thread. The model picker also lists the agents with their icons and has Tide chosen; there is no separate choice of an agent. An agent brings its model; a model chosen directly works without Tide. Otherwise it works like T3's new thread: the computer below at the left, the provider's logo in the model picker, the worktree by the defaults without showing one; permissions do not appear. A chosen project, Page or Block puts the thread into its group. A thread starts private, in a private Area that only links to the Page; one click shares it, with other people once Sync exists. Snooze takes the whole thread out of Needs you until the chosen time, also with an open question. Done replaces Settle: by itself after a merge or an accepted result, otherwise by one click; an agent saying it is finished is not enough, and writing into a Done thread continues it. On an open question Done offers to close it without an answer, with Undo, and the agent is told that none comes. Threads that change the same files run one after another. A Git result shows the same tabs as its card in the overview after the answer: video first, files, tests, review; whole diffs open in both, every file folded. The question whether to merge belongs to the project overview with its cards, where video and diffs open too; inside a thread merging works as in T3. Actions are one quiet line as in T3 that unfolds down to the exact command and code; every changed file opens, and files, tests and reviews look clearly different. Helper agents stand among the actions, and a Git project's details card shows the lineage as T3 does.
  - *Running work* (approved 2027-01-02): one sentence at the top of the overview says where the whole work stands. A running thread can be handed to Tide, which reads its state and goes on, and taken back. Tide stops and asks after two rounds of corrections or when the work goes beyond the request. A thread looks after its own pull request and reports only when it is ready or needs help.
  - *Composer* (approved 2027-01-02): the target stands beside Attach as icon and title, never inside a thread started for one piece of work. Tide shows no model; only a thread a person starts does. The composer ends with the Chat column, never under the details card. An open question takes its place in the thread and can be folded and answered later; several fold into one line and unfold with a counter as in T3, going on to the next after an answer, and “< 1/3 >” steps back and forth at any time; each card in the overview has its own field.
  - *Light seam:* everywhere, it goes as soon as the person edits the smallest whole thing (Block, cell, mail draft), because that accepts the rest of it; a change made through Tide keeps it.
  - *Sending* is a right, not a line in a prompt: without it an agent only writes drafts; a person may give it to a mail agent.
  - *Approval afterwards* only where Undo works. Mail, purchases, merges and deletions outside Liquid ask first.
- **No agent memory** (approved 2027-01-02, ADR-0477). Move what persistent agents keep in their memory folder into Instructions, Skills, Pages and Tables, show an agent's own ones in its section of Capabilities, and turn off harness memory for agents Liquid starts, never in the person's own setup. A correction goes into the agent's Instructions or a Skill.
- **Quick capture** (approved 2027-01-02). A shortcut takes voice or text and saves it at once unchanged in the private Page “Notes”; then Tide proposes a place, with Undo. Ignored, it stays in Notes, and it never appears in Needs you. Dictation writes live into the field. Check before building whether the shortcut works over other apps on each Linux desktop.
- **Quick prototypes** (approved 2027-01-02, before Sync except working together in real time). Extend the Whiteboard instead of a second canvas or a design program.
  - Agents read the Whiteboard, place and arrange notes and draw diagrams.
  - Apps, Pages and Tables lie live on a Whiteboard beside sketches and pictures, to compare drafts.
  - Mockups are ordinary Apps: a person clicks an element and changes its text or color directly, or tells the agent.
  - Crop and rotate work without AI. Other picture changes go to an agent that can make them, without a picture model in Liquid: mark a spot, describe the change, and the result is a new version beside the original.
- **Shared space** (approved 2027-01-02, after Sync). People and agents work on one Page. Who is present shows at the top right, and a click follows that person or agent; pointers and presence are never stored and never in History. Agents put several drafts on the Page, and a person edits their texts directly. An agent that notices a change asks instead of changing silently, only when its own work is affected and with at most one open question. An idea round is a template of general parts (Table, hidden entries, votes); hidden entries are the one new part.
- **Harness manager (approved 2026-12-16, ADR-0360).** An agent that changes other agents' configuration, except what applies to itself or widens a capability. Security review first.
- Clarify Diff coverage using T3 wording. Show remote stream end reasons (ADR-0327). Android follows host links.
- Finish the [Liquid look](docs/design/mockups/liquid-look.html). Collapse review into the Page end margin. Supply old values for strikethrough and Page-wide notifications for review counts and Edited after Automation or remote edits. Allow window dragging during dialogs and overlays.
- [Git](docs/design/mockups/liquid-git-where-it-applies.html) review requests and assignments need the Inbox. Branch display after git init awaits T3 (0.1.18 contract). Scope threads and profiles by Workspace (ADR-0366).
- **Left from GitHub Sources (ADR-0363).** Ask T3 for what its 0.1.18 lists lack: PR assignees, reviewers, milestone, comments, changed files, merge time, sort and head repository (to skip fork PRs in Branches); issue milestones and linked PRs; branch date, author and ahead/behind (Updated, By, Behind | Ahead; Yours, Active, Stale tabs); rate-limit reset time; repository visibility. Then: clone-folder browsing on the host, column-header keys (⏎ sorts, ⌥↓ menu), “Refreshing…” without a spinner under Reduce motion, Charts and formulas over Source lists, `@` in Page text listing Pages and View tabs, and keeping View tab links live when a host edit of the instruction or skill is taken over (today they become GitHub addresses).
- **Capabilities.** Show scripts and MCP servers on Pages only through synced Views. Add `{{name}}` parameters (with GitHub Sources' `repository` and `default_branch` values), MCP secrets, held agent Page edits as for code, non-ASCII instructions once titles allow and per-host live requests for offscreen and cross-device status.
- **Left from Capability sets.** Say beside a host without sets how many of its threads lose their own changes at its first Apply; its answer about sets does not tell yet. Take Skills from a folder or repository, read-only and with updates (approved 2026-12-26). Import prompts from Codex and Claude Code, showing “from Codex” or “from Claude Code” on the skill. CLIs and environment in a set and catalog entries for providers beyond Claude Code and Codex; T3 has no thread override for CLIs, environment or a scheduled task without a thread. List unused CLIs linking to Sources or Files. Check Claude Code's user-level AGENTS.md support before replacing CLAUDE.md. Override system instructions only where supported.
- **Left from the Conversation Block.** Conversations among people; whether a Page's Conversation is listed with all others; a template that brings a Conversation ([mockup](docs/design/mockups/liquid-app-concept.html)).
- **Left from the Workspace Blocks (approved 2026-11-01).** On a Block shown on several Pages, a marker “Synced · on 2 Pages” that names the others. In the Block menu: Add to Page…, Copy link to Block, Move to, Protect, and Remove from this Page apart from Delete everywhere, which never deletes a Table. A dialog that lists dependents before a Block with some is deleted.
- Measure typing to settle in a 256 KiB Capabilities Code Block, SetCodeText, tree reload, host check and apply per following host ([report only](PERFORMANCE.md#liquid)).

#### M3a — Local Workspace foundation

**Done when** offline users can create and navigate Pages and Sources, act on a blank Page, edit, connect and reuse Blocks in synchronized Views, arrange responsively, assign Roles, run an Automation and recover deletion cascades through History.

#### After M3a

- Complete [Linux](liquid/README.md#linux) font list. Add PDFs over 50 MB, saving copies with notes and printing. When keyring 5 is released, move to its zbus 6, as parts of zbus 5 are unmaintained, and drop our own reconnect to the keyring. Mock up Liquid's own title bar.
- Before Windows Liquid ships, keep shortcuts with Ctrl+Alt from taking characters typed with AltGr, such as `{` and `€`.
- Bring Windows and Android clients with native keystores, Automerge CI, desktop folder selection, link clipboard readers, the `liquid` link scheme and PDFs with pdf.js.
- Under [ADR-0468](docs/adr/ADR-LOG.md): make a change in an App with a very large Table faster (1,400 rows take 0.33 s on a Windows 11 laptop).
- Name the serif face that draws Chinese in slides and sheets on Linux, Windows and Android; macOS uses its own Songti.
- Remove `overlay_semantics.dart` once the pinned Flutter keeps every open overlay in the screen reader's tree ([flutter#197102](https://github.com/flutter/flutter/issues/197102)); its test then passes without it.
- On macOS a screen reader hears no text field's name, in Liquid and in its Apps, until the pinned Flutter passes it on ([flutter#197101](https://github.com/flutter/flutter/issues/197101)).
- Move from Flutter 3.47.9 to the stable release of February 2027 (approved 2026-12-31). 3.50.4 hides nested menus from screen readers ([flutter#197102](https://github.com/flutter/flutter/issues/197102)) and scrolls slower on Linux. Try it on Intel and NVIDIA under Wayland first ([flutter#199278](https://github.com/flutter/flutter/issues/199278), [flutter#195822](https://github.com/flutter/flutter/issues/195822)).
- Remove the large-circle correction once the pinned Flutter contains [#196997](https://github.com/flutter/flutter/pull/196997).
- **Left from tabs (ADR-0368).** Mock up and sequence side-by-side splits, Tide's tab and the Inbox rail entry. Until Inbox, offscreen agent questions show Waiting. Calls and meetings follow core functionality.
- Consider `MallocLargeCache=0` for the Mac app: macOS keeps large freed blocks, so opening and packing big Tables can leave over 1 GB in use. It is not in Apple's manual. Check drawing first, and that it holds at a start by link, as login item and after an update, but does not reach child processes.
- For a Workspace whose file is damaged, a button that moves the file and those beside it to another folder and then asks for a good copy; until then the person moves them.
- Localize Liquid text. Remove the [removal of the Liquid key](docs/adr/ADR-LOG.md) (ADR-0432) and its tests before release.
- Automations, after Fill (ADR-0387): choose the Local model, its runtime and the least memory, then add its process without network, its download with the file check, and a trial on at least 100 real rows; until then the app hides the feature. Then rows from an incoming webhook, after its own security review and with a decision on who checks rows where no Local model runs.
- Add Automation notifications using Source column formulas. Decide cross-Page storage for synchronized Chart and Calculation Views.
- Left from the Tables concept (ADR-0244), next: more field kinds (person with sync).

- **Left from assigning rows (ADR-0375, [mockup](docs/design/mockups/liquid-rows-and-agents.html)).** A row’s Page going along in the message, as data like its fields; today the message only says that there is one. Access to only the assigned rows as a third choice, for one row too; every way in (cells, Pages, search, links, formulas, copies, Apps, new rows) must check it and refuse by default. Trusting a Source, so that rows showing its text start by themselves; today its text counts as from outside.
- **Left from selecting rows (ADR-0413).** Selecting rows in a View over several Tables and in a Calendar; dragging several rows onto a group of a Table.
- **Large changes beside the Workspace.** One change that starts agents on 1,000 selected rows holds the Workspace for 3 to 5 s until its question and as long after the answer: the core makes the change twice, and each start reads all starts that wait; taking back a button pressed on 1,000 rows holds it for 2.7 s (50,000 rows, release build). Such changes should run beside the Workspace, so people go on working meanwhile.
- **Left from comments (ADR-0385).** Naming agents on other agent hosts, once their threads have Workspace access.
- **Later.** Mail in Messages and cloud storage in the Library (names chosen for them 2026-12-16), and uploaded pictures as Page icons.
- **From the first public release on.** Meta-Harness then also accepts the API version before its own (ADR-0406): decide whether a tied thread may move to such a host ([Moves](SECURITY.md#device-calls)).

#### M3b — Apps and agent actions

Confine the [App worker](SECURITY.md#liquid-app-runtime) on Windows.

**Done when** Liquid AI builds an interactive App over connected data without user build or deployment work. Users can inspect and restore versions, permit selected CLI/API actions and share within a Workspace once M3c adds human Roles. All paths share permission, mutation and History checks.

Before an App can show a picture a person chose in its file field, decide how to isolate the image decoder, which today runs in Liquid's own process.

Build Tab scrolling as in Chromium, and keep a Korean syllable whole when its parts stand in two elements. Take over the prototype of structural animations only once its stability and performance checks pass (ADR-0431).

App CSS leaves out, until Apps ask for it: `background`, `text-decoration` and `vertical-align` in `::first-line`, insets in `animation-timeline: view()`, custom properties that change in `@keyframes`, `@media` and `@font-face` in the `<style>` of an SVG file, movement of an SVG file in `url()`, breaking one long `<ruby>` between two lines, `<bdo>` and `bidi-override`, vertical tables, columns and text fields, `vertical-lr` and `sideways-*` text, `list-style-image`, shapes, emphasis marks, vertical combinations and MathML beyond the [App markup and CSS subset](liquid/liquid-app-runtime/AUTHORING.md), conditions on `@import`, splitting a table, flex or grid box between columns, dates in time zones other than the person's and UTC, `aspect-ratio: auto <ratio>`, `%` next to lengths inside `abs()`, `mod()`, `round()` and `hypot()`, and in fonts default variation sequences and own left side bearings. App render on Windows waits for the confined App worker.

After M3b add agent annotations and image versions as Media Blocks without changing originals (`liq` commands and `liquid-media` skill), plus in-app human draft editing with the same checks.

#### M3c — Central sync, mobile and headless execution

- Implement [resumable sync](docs/concept/V-Spec_Liquid.html#sync), human Roles and server retention and legal holds for purge. Show both concurrent field values after mockup approval. Decide how to keep concurrently applied App versions intact before sync.
- Design a short-lived channel for presence and live cursors: the Sync Server as specified exchanges committed changes only.
- Invite a person by a link with a Role, an expiry and revocation, only into the installed app (approved 2026-12-25).
- Decide before sync how both objects stay when two devices make the same ID, which leaves one: a capability set with its Area's ID, sets and Code documents with given IDs, one new file path in an App, an agent's Role or grant entry.
- When a device takes in changes, mark each row's Page again by the Blocks it holds, with its search entries and Table Views: one device may take its own first write back while another writes on the Page.
- Before sync, keep the text after the caret single when two devices paste code into the middle of the same Section at once; each paste moves that text to a new Block.
- Enforce read limits across concurrent additions (500 fields/options or paged/async reads, drawing element and point caps per page and overall). Recalculate affected Section values on Table/Page merges through the shared mutation and History path.
- Settle the format of an Action's record before the first sync, as every device then keeps and sends it: one typed character takes 597 bytes and one Cell 616, of which 125 repeat the document and change already named (`heads` beside `changes`); an import of 5,000 Pages takes 1.37 MB, 0.58 MB of it that repeat.
- Give that record also a lasting device ID, an order that is the same on every device (today a local counter), room for a signature, and one unit with its document changes. ⌘Z needs the device, as it goes by person today.
- **Delete for good before sync.** A living Page or Table is rebuilt as a new document; merged with a device that holds the old one, deleted content returns and later edits hide. Give each document a generation that is never merged with an older one, decide what happens to late edits, and let a shortened Action record win over the full one.
- **Rights before sync.** A Role's rights are one list, built-in Roles are made under fixed IDs on first change, and an agent's access is one field, so a merge can bring back a right that was taken away. Store one entry per right and fixed first entries; decide that a removal wins.
- Derive the IDs of what an approved Proposal or an Automation run creates, so that two devices make one row, not two. Decide which device runs an Automation at set times or one that starts an agent, and whether Fill and Assign start for rows that arrive from elsewhere.
- Store a file Cell's files as one entry each, as choices are, so that files added on two devices both stay. Show values that a change of field kind on another device hides.
- Carry a format number in the exchange, so that a device with an older Liquid stops and says so. Replace the stored word "You" with the person's ID before a second person joins.
- Give each device a reserve of row numbers from the Sync Server, which learns neither prefix nor rows, and number a row added without one once the device is online (ADR-0386). The data needs no change.
- **Two rows merged in opposite directions on two devices.** One row stays with all values, but links the other device had moved to the deleted row show nothing until one of the two merges is undone. Let links follow the row that stayed.
- **A row moved on two devices at once (ADR-0404).** Each place a row left stores its pointer, the matching and, on the target row, the Page and the ID; the merge needs this rule:
  - *Which move wins:* the pointer at the place the Page's ID derives from decides, by Automerge's pick among the two values, the same on every device. The pointers of all other places follow it, whatever a merge picked there.
  - *The other target row* lives only while the deciding pointer names it, which is checked where rows are read; so ID and Page stand on one row. It counts as moved to the winner: links to it resolve, and its move stays in History. Each of its values that the winning row lacks or holds differently goes once into the list at the top of the Page, headed by its Table's name.
  - *Its Page:* both rows name the same document, so text and comments merge by themselves. If the losing move left comments and versions behind, the Page it made stays as a closed Page; if the winning one did, the old Page is closed and the losing row's later text stays in it.
  - *An edit of the old row meanwhile* is carried over by the stored matching if the target's cell has not changed since, and goes into the list otherwise. A row deleted on one device and moved on the other lives.
  - Test with the random model in `moved_rows`, on two replicas that merge.
- With Area keys, a move into another Area stores the Page anew under that Area's key (ADR-0404).
- After a merge, two Capabilities with the same name must not silently drop one from the export to hosts or let a set switch on the wrong one. Proposal: send neither, apply the rest and show it on both.
- Add the [Page on a phone](docs/design/mockups/liquid-workspace-pages.html), phone annotation, Phone preview, long-press handles, focused editing, and touch selection handles, magnifier and iOS cursor dragging in the [line field](GLOSSARY.md#pages-and-navigation).

**Done when** full laptop, phone and explicitly opted-in headless replicas converge through the Sync Server, work independently offline and resume without silent loss. Server agents stay within Workspace and Role. Co-location preserves the [separate responsibilities](VISION.md#topology-and-ownership-invariants).

#### M3d — Extension ecosystem and MCP adapters

Ship a versioned Block SDK and signed, sandboxed Registry excluding arbitrary native code. Map MCP imports and exports to permissioned typed App actions, with optional Views and compact CLI access.

**Done when** installed packages are isolated, upgradeable and responsive, and users can authorize an integration once and invoke the same actions from Liquid or an authorized agent without MCP knowledge.

## AgentPulse — last roadmap item

After all other work, decide [v0 formulas](docs/decisions/open-decisions.html#d-010), compute and store [AgentPulse](GLOSSARY.md#roles--layers) in Meta-Harness and expose it through the CLI/API.
