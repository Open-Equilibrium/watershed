# Glossary

Use these names consistently. For behavior see the [topic index](README.md#topic-index).

## Roles & layers

- **Platform** — Watershed's two independent products. **Meta-Harness** (`meta`) is its **Control layer**, orchestrating CLI agents. **Liquid** (`liq`) is the local-first workspace and app builder. **Wedge** — first use case for adoption.
- **Topic branch** — short-lived branch for one change to main. **Unpublished commit** — commit never pushed or shared.
- **Agentic Engineer** — person responsible for configuring agents and their limits. **Meta-Agent** — agent operating Meta-Harness, built in or external (**BYOA**, Bring Your Own Agent).
- **Agent host** — installation account where Meta-Harness runs agents, possibly on a linked machine, VM or container, identified by T3's environment ID. No replica required. **Host pressure** — a host's shortage of memory, disk space, CPU or disk I/O, as T3 reports it. **Force stop** — killing the processes of a thread's agent; its thread stays. **Active agent host** — default host for project threads from Liquid's New thread picker.
- **Meta-Harness service** — `meta serve`, owner of a data folder, T3 server and client API. **Login service** — per-user launchd agent, systemd user unit or Windows logon task that runs it.
- **Meta-Harness API version** — exact handshake version named in `meta-harness-api`. **Meta-Harness agent executor** — host-local launcher and supervisor of whole CLI processes.
- **Configuration block** — named instruction, skill or MCP server. **Configuration proposal** — change awaiting approval. **Configuration revision** — state numbered from zero, incremented on approval.
- **Harness home** — Meta-Harness-managed configuration folder for one harness. **Follows** — the host applies Capabilities from one selected Workspace. **Take over** — copy what an agent host has into Capabilities; at the first open this includes its Capability sets.
- **Remote access** — opt-in service listener on Tailscale addresses. **Pairing code** — single-use invitation. **Pairing name** — unique client name used for revocation.
- **Device token** and **Host token** — credentials issued to a paired device and linked host respectively, with [different scopes](SECURITY.md#meta-harness-service-and-configuration).
- **Permission mode** — autonomy chosen for a thread or profile (`approval-required`, `auto-accept-edits`, `auto` or `full-access`). **Access level** — receiving host's ceiling on a linked host's agents.
- **Host link** — directional Meta-Harness pairing for T3 setup and persistent agent transfer. **Peer link** — T3's own connection to another server's `/mcp`.
- **Host move** — T3 thread handoff followed, for persistent agents, by memory and routine transfer. **Preview relay** — tunnel to one loopback port on the thread's host.
- **Adapter** — T3 provider or local ACP integration normalizing harness commands and events. **Agent event** — translated T3 thread event retaining its sequence number. **Partial output** — running tool's complete output so far, replacing the previous report.
- **Sandbox** — OS, container or VM enforcement of specified restrictions. Qualify the mechanism and scope. **Access-control list (ACL)** — OS entries granting or denying named users or groups rights beyond file modes.
- **AgentPulse** — planned Meta-Harness metrics for rework, first-attempt success and cost per productive outcome. Liquid displays them.
- **Agent profile** — persistent identity, project, model, capability set, private memory, threads and routines on one host. **Agent display name** — editable title distinct from the stable mention slug.
- **Scheduled task** — T3 task that runs a prompt on a schedule or webhook, in one thread or in a new thread for each run. **Routine** — scheduled task waking a profile's current thread. **Delivery** — whether its message waits in the queue or steers a running turn. **Webhook delivery** — one request to a webhook task's address and what became of it. **Destination** — whether runs start new threads, continue one thread, or use one thread with a fresh session each. **Subagent** — delegated thread reporting to its parent within the parent's authority.
- **Artifact** — named report published on GitHub for one revision of a pull request, as text, an HTML page or both. **Session record** — exported T3 thread record, turn metadata and omissions. **Turn** — one T3 run, numbered with its checkpoint and diff.

## Liquid primitives

- **Workspace** — owner of content, settings, permissions and History. **Area** — unit of Roles, replication and encryption within it.
- **Liquid replica** — complete local working copy. **Headless replica** — UI-free replica of opted-in Workspaces for off-device execution. **Compliance replica** — independently keyed company replica for search, holds and data-loss checks.
- **Sync Server** — central resumable exchange for committed changes. **CRDT** — conflict-free replicated data type whose independent copies converge deterministically on merge.
- **Replica key name** — random keystore lookup name stored beside the database. **Recovery key** — alternative way for a person or company to regain Area keys without a signed-in device.
- **Device table** — local layout and recents data outside sync and History. **Rust–Flutter bridge** — asynchronous calls and bounded streams between Flutter and Rust.
- **Page** — authored ordered Block Views in flow or grid layout. **Home Page** — Page whose document stores a Block. Tables have none.
- **Block** — typed, addressable content or functionality. **Block Type** — versioned state, behavior, Views, ports, actions, permissions and responsive capabilities shared by one kind.
- **View** — placement or representation sharing a Block's state. Duplication creates a new Block. **View tab** — named Table, Board or Calendar layout with grouping, sorting and filtering within a Table View. **Joined field** — column of a View over several Tables that shows one field of each; its **joined values** group their options.
- **Connection** — explicit typed, permissioned relation between stable Block or Source ports, independent of layout. **Source** — external resource such as a read-only local file or folder.
- **Repository Source** — Source naming one GitHub repository; its pull requests, issues and branches are its three **Source lists**, each with its own View tabs (saved filters, sort and columns, not a layout). **Read through** — device-local choice of the agent host that reads a Repository Source.
- **Automation** — Workspace rule with trigger, conditions and steps under a Role. **Needs attention** — disabled until a broken Table or field reference is repaired. **Assign** — Automation step that hands a row to a new thread or a persistent agent.
- **Role** — reusable allow-only permissions. Can view, Can edit and Can manage are Workspace templates. Shared profiles offer Can use and Can edit. **Protected** — requires object-specific change rights on a Table, Page or Source while retaining Area read access.
- **Grant** — authorization for one thread on one agent host, naming a profile, Role, optional Area and optional expiry, bounded by the profile and person granting it.
- **Sensitive change** — agent operation a Role holds for approval, by default deletion, permission, grant and Automation changes. **Proposal** — pending Workspace change awaiting approval or denial.
- **Action** — recorded mutation with actor, origin, target, operation, change, permission result, review status, correlation and reversal data. **Mutation pipeline** — shared validation, authorization, atomic write, recording and event path.
- **History** — attributed Workspace Actions supporting undo, revert and version restoration. **Delete for good** (purge) — [irreversible local removal](SECURITY.md#liquid-workspace-access--external-agent-edits) of earlier versions or deleted data.
- **Workspace CLI/API** — typed access to permitted reads, mutations and App actions. **Workspace channel** — owner-only local socket carrying one JSON request per `liq` call.
- **Liquid agent skills** — `liquid-workspace`, `liquid-tables` and `liquid-apps`. **liq link** — symlink to bundled `liq` in the support folder's `bin/`.
- **Liquid AI** — built-in assistant shown as Tide, limited to Liquid actions. **External agent** — outside caller of the Workspace CLI/API. **Other agents** — shared profile for threads without a persistent or built-in agent.

## Pages and navigation

- **Open tab** — one open Page, Source or thread in the bar above the content, listed per Workspace and device. **New tab** — open tab in which nothing is open yet.
- **Rail** — column switching sidebar content. **Library** lists Areas, Tables and Templates. **Messages** lists agents and threads. **Explorer** — navigation treating Pages and Sources as peers.
- **Command Center** — ⌘K search, navigation, actions and Tide. **Slash commands** — Block insertion choices under `/` there or in an empty Paragraph.
- **Liquid key** — optional Caps Lock shortcut modifier and launcher. **Reveal key** — hold for contextual shortcuts, Liquid key when enabled and ⌘ otherwise.
- **Liquid Serif** — [renamed Gentium Book subset](THIRD_PARTY_NOTICES.md#liquid-serif) for Page titles and section headings.
- **Arrange mode** — responsive grid editing. **Tile** — Section or other Block View placed by column and span on the 12-column grid. **Block handle** — ⋮⋮ grip for moving a Block or opening its menu.
- **Page template** — reusable composition of Blocks, Views, Connections and Automations saved from Arrange mode.
- **Section** — rich-text Block containing Paragraphs up to a separator, different Block or Page edge. **Paragraph** — body text, heading, list item, to-do or quote. **Section outline** — heading navigation at the right edge.
- **Line field** — text field that lays out only the lines in view and takes a row of its own between two lines. **Code Block** — syntax-highlighted source displayed without execution. **Capabilities** — fixed Area for agent configuration. **Capability set** — named selection of Skills and MCP servers from Capabilities that a thread starts with. **Default set** — set for new threads without an agent. **No set** — choice that gives a thread only the instructions and Liquid's skills. **Tool choice** — what a capability set gives of one MCP server: all tools, only those the server marks as reading, or selected ones. **Tool relay** — Meta-Harness process between an agent and an MCP server that a set limits; it hides and refuses the other tools. **Direct entry** — second T3 entry of a limited MCP server that asks for a sign-in, for the sets that give all its tools. **Custom** — state of a thread that has its own tools and follows no set. **Fixed version** — exact version in an MCP server's `npx` or `uvx` command, not of the packages it depends on. **Code document** — named script or MCP server document containing one Code Block.
- **Math Block** — typeset LaTeX without evaluation. **Section value** — inline chip with a formula's latest result.
- **Table** — typed fields and rows in an independent document (Database Block in core). **Row Page** — the Page a Table row owns, with the row's fields above its Blocks; it exists from the first text or Block on. **Table picker** — searchable Table chooser.
- **Formula field** — computed row values. **Link field** — references to rows in a designated Table. **Button field** — Automation trigger without a stored value. **Agent field** — the thread that works on the row, with its state from the agent host; at most one per Table.
- **Several values** — setting of a Select or Link field whose cells hold any number of its options or rows; the other setting is **one value**.
- **Total row** — tab footer counting visible rows and aggregating fields. **Calculation Block** — labeled values or formulas in lines.
- **Chart Block** — bar, line or pie plot of connected Table groups or Calculation lines. **Used by** — list of Tables and Calculation Blocks reading its points.
- **Media Block** — displayed image or file. **Attachment** — encrypted file parts in the replica deduplicated by SHA-256.
- **Whiteboard Block** — unbounded canvas. **Drawing** — independently mergeable elements on a Whiteboard or annotated Media Block.
- **Sticky note** — square with auto-fitting text. **Picture** — aspect-preserving image Attachment. **Shape binding** — arrow endpoint or centered text that moves with a shape.
- **Conversation** — one exchange in Messages, among people or with an agent; as a Block it shows on a Page. The Block shows an agent thread and stores only its reference: agent host, thread ID and last seen title. **Inbox** — cross-Conversation and Table queue for approvals, questions, mentions, messages and upcoming tasks.

## Agent surface

[Interaction patterns](docs/design/guidelines.md#patterns) and [session boundaries](SECURITY.md#meta-harness-agent-sessions) govern these controls.

- **Agent surface** — Liquid's session UI. **Start page** — recent threads and new-thread setup before the first message. **Input area** — composer or agent question.
- **Thread list** — sidebar combining responding hosts. **Thread list section** — Snoozed, Settled, Pinned, Working or active grouping. **Thread card** — row with project, title and host. **State word** — status shown in place of time. **Woke** — back from Snooze and not opened since. **Sidebar scope** — chosen projects and agent hosts whose threads the sidebar shows.
- **Pin** keeps a thread near the top. **Settle** shelves finished work. **Archive** removes it from the list until restored. **Mark unread** moves the read mark before the last finished run.
- **Snooze** hides a thread until wake time or a request for the person. **Snooze option** — configurable duration or scheduled wake time.
- **Thread notification** — a macOS alert, sound or notice in the app when a thread finishes, fails or needs the person.
- **Thread details** — session information and controls beside the Chat or in a popover. **Lineage** — parent, forks and subagents. **Machine load** — host CPU, memory and disk usage.
- **Context window** — tokens a model accepts per request. **Thread statistics** — reported tokens, working and tool time and tool outcomes per turn.
- **Provider status** — T3 instance headline, detail, version and state. **Text generation model** — T3's selection for generated text. **Source control writer model** — optional override for commit, PR and branch text. **Provider update** — installing a newer version of a provider's CLI on its host. **Tool approval** — a person's lasting permission for one T3 tool in one project. **GitHub account rule** — the `gh` login a host uses for one owner or repository instead of its default account. **Fallback model** — model a new thread starts with while the chosen one's provider is out of usage.
- **Client settings** — device-local preferences. **Worktree cleanup** — T3's removal rules subject to project overrides.
- **Project (Liquid)** — folder for thread execution. **No project** — thread with a dedicated scratch folder. **Project action** — named T3 project script.
- **Git thread** — T3 reports its folder as a repository. **Git project** — last-known host project with a remote, even offline. **Git integration** — [T3 operations presented in Liquid](SECURITY.md#mvp-vcs-boundary).
- **Diff panel** — file changes by turn. **Review comment** — line feedback attached to the next message as `review-comment`.
- **Rich text composer** — composer that draws the Markdown of its draft while the draft stays that Markdown. **Composer attachment** — file uploaded to T3's store and referenced by ID in a message. **Prompt stash** — prompts set aside for any thread with their files, pending reply, review comments and Browser annotations, up to 100. **Queued message** — message waiting for its own turn, in the order Meta-Harness reports. **Private text** — a stashed prompt, the recent searches, the unsent line comments or the open panel tabs, [encrypted on this computer](SECURITY.md#private-texts). **Citation** — quoted assistant text linked with `t3-citation://`. **Thread link** — `liquid://thread/{environment ID}/{thread ID}`, optionally with a message ID, which opens that thread or prompt in Liquid. **Event row** — Chat line for what happened between messages, such as a compaction or fork. **Working row** — Chat line saying how long the running turn has worked or what it waits on. **Background work** — what a thread leaves running after its turn. **Secret request** — T3 prompt to supply or decline values outside Chat. **Pasted key** — API key recognised in a paste and kept out of the draft until the person secures it, which leaves the path of its [file on the host](SECURITY.md#meta-harness-agent-sessions) in the message. **Fresh session** — provider session begun by `/clear` with the next message; the agent does not see earlier messages, which stay in the Chat. **Compact and send** — message sent after compacting a large history whose cache went cold. **Suggested prompt** — the provider's predicted next message. **Worktree setup** — T3's steps to prepare a new thread's worktree, with the project's setup script. **Multi-model send** — one prompt sent to several chosen models, each starting its own thread in its own worktree.
- **Right panel** — area beside the Chat holding a thread's **panel tabs**: Browser, Terminal, file, side chat, Files, Diff, Pull request, Linked items and Subagents. **Side chat** — fork of a thread kept in its parent's right panel, for a question that leaves the parent's turn alone. **Preview tab** — file tab the next file replaces until it is kept.
- **Thread terminal** — shell in the thread's working directory. **Files tab** — checkout tree and preview. **File picker** searches names. **Project search** searches contents.
- **HTML render** — isolated inline agent-authored page. **Browser tab** — local WebKit preview. **Server browser tab** — streamed agent-host browser with human takeover.
- **Browser annotation** — marked elements, regions, strokes, styles and screenshot sent as `preview-annotation`. **Separate preview window** — floating panel holding the live Browser page.
- **Device toolbar** — responsive, preset or custom page sizing. **Aspect-ratio lock** — preserves proportions when one dimension changes.
- **Pull requests page** — project PR list. **Pull request tab** — branch PR details and review controls. **Linked items** — right-panel tab with the issues and PRs linked to a thread. **Review guide** — requested agent tour of a change.
- **Issues page** — project issue list and details. **Workflows page** — host runs and steps. **Usage page** — cost or tokens by provider and time window, and subscription limits. **Reset credit** — provider-granted, one-time reset of a subscription limit. **Usage access** — T3's per provider instance permission to read that agent's usage on its host.

## Apps and extensions

- **Block SDK** — versioned contract for reusable Block Types. **Block Registry** — catalog of signed, isolated, capability-scoped packages.
- **App** — Workspace-local functionality with versioned UI, typed actions and explicit capabilities. **App Block** — Block exposing an App through Views.
- **App SDK** — contract for creating Apps. **App kit** — TSX components and Drawing primitive rendered by Flutter. **App view** — one open UI session rendering `ui.tsx` and handling its events.
- **App Runtime** — local build and execution environment. **App worker** — QuickJS helper process. **Confinement** — OS restriction required before sending App code to that worker.
- **App host** — Liquid's side of the worker channel, authorizing reads and applying writes as one Action. **App action** — typed operation callable from UI, Connections, Automations or authorized agents. **MCP adapter** — mapping of external MCP capabilities to App actions.
- **App declaration** — default export defining owned Tables, queries and actions. **Connection alias** — declared name bound to a stable external Table ID. **Read set** — Tables read by a query's latest run.
- **App draft** — editable files and bindings beside the active version. **Check session** — draft run against forked data, ended by a draft change or any Allow, Deny or Revoke of the thread's grant. **App version** — numbered History point created on apply and selectable for restore.
