# Security

These boundaries apply across products. [Release targets](PLATFORMS.md) never enable unproven execution paths.

## Reporting a vulnerability

Report privately to **b-weber@gmx.at**, never in public issues. Include affected components and reproduction steps where possible. Please coordinate disclosure. Response and fixes are best effort, without deadlines or warranty ([LICENSE](LICENSE), §§15–16).

## Trust model

Harnesses govern their agents. Meta-Harness controls only whole CLI processes its T3 server starts locally. T3 session records and checkpoints may be incomplete. Liquid authorizes and records Workspace mutations. Source availability allows inspection and self-hosting but supplies no enforcement.

## Download trust

Download the platform archive and `SHA256SUMS` in a browser over verified HTTPS from [GitHub Releases](https://github.com/Open-Equilibrium/watershed/releases). Verify with OS tools before extraction or execution. No online bootstrap. Checksums detect divergence from published bytes but cannot authenticate a compromised channel. Branch CI does not prove [publication safeguards](docs/decisions/open-decisions.html#d-065).

## MVP VCS boundary

Meta-Harness's T3 server runs project Git on its host as shipped. Liquid presents it and versions only Workspace data. Watershed adds no Git rules or guarantees (ADR-0282).

- **Checkpoints.** T3 commits turn files under `refs/t3/` in the project repository. Restoration requires a session in its own worktree under T3's data folder.
- **Writes.** T3 uses host Git, hooks and provider login (GitHub via `gh`). Watershed never reads these credentials. Only the person initiates commits, pushes, PR creation, Ready, Merge, auto-merge, Revert, comment edits, review guides and publishing. Merge and auto-merge specify the displayed head commit when reported. Background fetch updates remote-tracking branches.
- **Prompt injection.** Ask, Explain, Fix, Fix findings and Add to chat put PR titles, links, branches, conversations, reviews and failing checks in the composer. From issue includes the key, title, link and body as untrusted data. Sending accepts that exposure.
- **GitHub Sources.** Rows come from T3 on the person's agent host and stay in Liquid's memory on the device, never on disk or in the Workspace; only the Source's owner/name and View tabs, with filter values such as a label or login, are Workspace data. `liq sources` lists these and their GitHub addresses to an agent whose Role reads the Source. A View tab an instruction or skill links reaches the agent as its GitHub address, read through the host's `gh` login for that repository; that issue and PR text is a prompt-injection surface the person accepts, as with From issue.
- **GitHub accounts.** Where the host's `gh` holds several logins, T3 picks one per repository: its own rule, else its owner's, else the default account, else `gh`'s active login; pull requests, issues, GitHub Sources and `gh` in an agent's checkout all follow it. Only the login names reach Meta-Harness and Liquid; tokens stay with T3 and `gh` on the host. T3 gives agents in a checkout on github.com or GHE.com the chosen login's token, so a rule also decides as whom they act there. A token in the host's environment outranks every rule, which Settings says; so does a token saved in T3's own settings, which Liquid neither sets nor shows.
- **Drafts.** Liquid keeps unsent line comments as a [private text](#private-texts) until sent or discarded. On its first start with an open keystore it moves the plaintext `pull_request_drafts.json` of earlier versions there and deletes the file after that.
- **Model inputs.** T3 uses the selected source control writer or, by default, the text generation model for blank commit messages, PR titles and descriptions and new branch names. The text generation model titles sessions. The review guide model reads PR changes. Inputs including staged changes, branch commits and diffs go to the respective model's provider regardless of session provider.

## Meta-Harness agent sessions

Meta-Harness starts pinned T3 on 127.0.0.1 with telemetry and `t3 connect` activity publishing off. It issues a local, unlogged owner bearer token per connection. HTTP reads of T3 `/api` routes (file previews, PR diffs) send it only to that loopback origin, without proxies or redirects. One service owns T3's data folder. Before launch it stops the process in `server-runtime.json` only if still running the pinned `t3 serve`.

T3 Permissions governs unattended actions. Full access, T3's default, gives agents and tools the user's OS permissions. A thread shown in two views keeps the narrower choice: a view raises a thread's Permissions only when the person chose more in that view.

**Tool approvals for a project.** Codex can ask to always allow one of T3's own tools in this project. T3 binds that approval to project, Codex provider, MCP server and tool, checks it on every call and accepts it only as the answer to the request that offered it. Liquid offers it only in a Chat a person has open and sends it on their click: not in a Conversation Block on a Page of another project, nor for a persistent agent or a delegated thread whose own or parent project differs or is unknown. Settings → Providers lists every approval of the connected host and revokes them; without an answer from the host it says so and drops none from the list. **Accepted risk** — any same-user process or paired device can answer or revoke in the person's place.

Liquid's queue holds at most 256 unconfirmed events and 256 waiting, merging only below 256 unconfirmed. Overflow drops waiting streaming text and reloads the Chat from a snapshot. **Accepted risk** — counts do not bound bytes. Huge events from a trusted agent can exhaust memory.

Liquid spells out characters that could hide or reorder content (e.g. `<U+202E>`) in tool names, actions, programs, files and targets, handoff models, sent file names, approval prompts, reasons, options and warnings, questions, headers, options and descriptions, secret request labels, reasons, field labels and placeholders, thread details and Git dialog names, titles and statuses, Diff and PR filenames and patch lines, PR timelines, review comments and guides, and issue bodies, comments and events. Edited PR comments restore those characters on write. Thread details links open in the default browser only over HTTPS or loopback HTTP.

Composer attachments cross the service socket as one base64 message to T3's loopback upload route. T3 allows 100 per message, 10 MB per GIF, JPEG, PNG or WebP image and 50 MB per other file. T3 stores bytes and removes stale unsent uploads. Liquid keeps bytes only in memory until sent or removed. The prompt stash (⌘S) holds prompts and copies of their files as [private texts](#private-texts) until restored or deleted. Discard deletes uploaded files from T3. Neither Liquid nor Meta-Harness logs contents.

Thread notifications, off by default, hand macOS a thread's title and no message text; its Notification Center settings decide whether the lock screen shows them. The last ten thread searches are a [private text](#private-texts) until Clear search history.

Meta-Harness reads the pictures and files of a Chat from the thread's host through T3's asset route (`ThreadCall::ReadMedia`). Liquid asks only for a sent attachment or a host path: a web address, another scheme or a network share in a reply loads nothing. Download writes one sent file under a free name in Downloads.

Secret answers pass through Liquid and Meta-Harness to T3's secret store. Both intermediaries hold values only in memory until sent and exclude them from storage, logs and errors. Remote answers use paired connections encrypted solely by Tailscale.

### Files and exports

- Image, PDF, audio, video and font previews use T3's checkout asset route over the same loopback path and service socket. Liquid holds bytes only in memory. Save file writes an unencrypted copy under its original name in Downloads without prompting. Watershed never sends it elsewhere.
- Notebook HTML retains only T3-allowed tags and attributes. WebKit disables page scripts and navigation. Content policy permits only inline styles and PNG, JPEG, GIF or WebP data images.
- Audio, video and font files, up to 50 MB, reach WebKit as data inside a page Liquid writes. Its content policy loads only that data and runs only Liquid's own script, which reports a file that does not play; navigation is refused. Closing the preview empties the page.
- For remote threads, Open in editor and Files hand macOS a fixed VS Code family, Zed or JetBrains Gateway link using T3's SSH address. Meta-Harness allows only Tailscale or mDNS, with letters, digits, dots and dashes in host and user, plus underscores in user. Neither may start with a dash. The editor connects with the user's SSH keys.

Export record writes prompts, tool output and per-turn changed paths and line counts to a new Downloads folder with user permissions. It copies no project file contents. Files remain unencrypted and local. The record may be incomplete.

Agents can modify any user-writable file including shell profiles, launch agents and Git settings. Diff covers only T3 checkpoints. Hiding whitespace can hide semantic changes such as Python indentation.

### Terminal access

Only local bearer clients and paired devices may run agents through the Meta-Harness API, open thread terminals or use preview relays. Linked hosts cannot use these calls. Terminals run the host shell with user permissions. Neither Liquid nor Meta-Harness logs or stores terminal bytes. T3 deletes logged output on close.

### Preview relay

- T3 tunnels one port per thread to that thread's own host loopback (127.0.0.1 then ::1), excluding T3's port. The host rejects other ports and limits each client to 32 simultaneous connections across previews and 64 KiB per write. At 16 unread chunks of up to 16 KiB, the relay pauses the tunnel without truncation.
- To preserve `http://localhost:PORT`, Liquid holds both 127.0.0.1 and ::1 on the same port for the relay's lifetime. It refuses to start if 0.0.0.0, ::, ::1 or 127.0.0.1 is taken there. No other listener can bind those exact loopback addresses while held.
- Local listeners require Liquid's account on macOS (`lsof`) and Linux (`/proc`), refusing unknown accounts. Other platforms omit that check. Same-account processes and browser pages can reach the listener. Watershed does not authenticate the development server.
- Relays end on disconnect, five minutes without bytes in either direction, Browser tab close or departure from the thread, or session drop. Neither Liquid nor Meta-Harness logs relay bytes, paths or addresses.

### Host moves and persistent agents

T3 owns thread handoff, refusal and recovery. Departed threads are read-only at source. [Persistent agent transfer](meta-harness/meta-harness-core/src/service/carry.rs) follows T3 departure over the host link.

- The source serializes the copy with Meta-Harness edits so it includes every accepted source change. It refuses edits during pending, departing and departed moves until permanent failure or removal. After the receiver acknowledges the memory folder and routines, the source retries agent removal until it succeeds or the thread leaves that move, and retains the old memory folder. A routine added or changed in T3 after it was sent stays on the source. If the departed thread is deleted after a failed or cut-off move, the source asks the receiver whether the agent arrived before it goes on, and without a certain answer keeps every routine it sent paused. Before the receiver answers no, it clears what a cut-off adoption left. It remembers the last 1,000 moves whose agent has left or was removed there and answers yes for those.
- The receiver requires a thread from the paired T3 environment and an origin session among that host's own live T3 `mcp-client` sessions under its current or retained old label. If the thread already has an agent, the receiver refuses adoption unless acknowledging the same move again without changes. An adoption becomes an agent whole or not at all. The receiver records every routine, the memory and the capability set it copies until the agent exists or the copies are proven gone. A later try brings untouched copies to the version carried then, under the invitation's current cap, and is refused while a routine or the memory was changed on the receiver. A one-time routine whose time passed on the way is left out and shown as removed. Neither a one-time routine that T3 removed after its run nor a thread's move to another project counts as a change. A capability set chosen there for the thread stays. The invitation caps agent permissions and each routine's runtime mode. Meta-Harness lowers the thread to the agent's permissions before its first message. Only receiver-defined routine fields survive. T3 runs a routine's gate script outside every permission mode, so a routine that carries one arrives switched on only where the invitation allows full access, and switched off otherwise.
- Unreachable receivers and lost answers trigger retries for that move after 1 s, doubling to 5 min until acknowledgement, replacement or shutdown. Unreadable memory (including over 100 MiB), refusal, missing link or ended origin session (revoked, expired or replaced on relink) fail permanently. The log records failure and the source agent becomes editable and removable again.
- Restart re-arms unfinished pending or departed moves. Permanently failed copies get one attempt with edits blocked only during that attempt. Failure to connect ends it, but a lost answer triggers normal retries.

An agent may ask to move its thread to another host. Its card names the suggested host and shows the text that continues there. Nothing moves until a person confirms the move dialog, where they may choose another host; Not now declines the request.

An agent may also ask to link another host. Its card only informs: it marks the agent's words as the agent's and shows two fixed commands. ADDRESS in `meta host add ADDRESS` stays a placeholder, since the pairing code goes to that address and an agent must not choose it. Liquid neither links a host nor takes a pairing code. Decline answers T3; Dismiss hides the card until Liquid restarts and leaves the request open.

A person's change to a routine, on the Scheduled tasks page or the agent's card, counts as the person's only for the fields it touched. An edit writes only those, and what the agent changed in the same turn is still held or offered for undo.

A persistent agent may edit its name and `instructions.md` in its owner-only memory folder and its thread-bound T3 routines. After a scheduled or webhook turn, Meta-Harness rolls these configuration changes back and holds them in Chat for approval or discard. Person-initiated turns, including mentions, show changes with Undo.

**Accepted risks.** An agent acting as the user outside Meta-Harness can bypass review. Content read during a person's turn can induce unwanted changes. A held change stays in effect until the turn ends. A new routine could run once in that interval. Attribution uses the last completed turn, even for external edits to `instructions.md`, so those too may be held after a routine. A routine changed in T3 itself counts as the person's change while no turn of the agent runs, but during a routine's turn it cannot be told from the agent's and is held.

## Meta-Harness service and configuration

One service owns each data folder and listens on 127.0.0.1. Only admitted callers may send service socket messages, up to 176 MiB. T3 binds loopback and publishes via Tailscale Serve HTTPS when installed. Local service access requires a fresh 256-bit random bearer token each start, never logged, in owner-only `connection.json` with the address. At most 32 handshakes run concurrently. Other accounts can reach the port but lack the token. Web pages cannot set its header. Every same-user process, agents included, can read it and act as the user. Such a process, like a paired device, can change custom model prices, update provider CLIs, use a reset credit and answer for usage access; only the app asks the person.

**Usage access.** T3 reads an agent's usage on its host only while that provider instance is allowed: its session history or usage database, and for some agents its sign-in or key, sent only to the agent's own provider for limits and reset credits. Liquid asks once per provider instance and agent host, and only a click on Allow or Don't allow, or the switch in Settings › Providers, answers from Liquid; no agent tool, Conversation Block or App can. Closing the question answers nothing, and the question never replaces an answer that is already stored; only the switch does. T3 saves a provider instance as a whole, so another client's change to the same instance in the moment between reading and saving is lost, and an instance deleted in that moment comes back, as with T3's own app. Liquid receives token counts, cost, session counts, folder paths, plan, account email and limits, never a sign-in, key or message. Linked hosts cannot answer. Accepted risk: a same-user process and whoever may write T3's settings can.

On Windows, owner-only means an explicit, non-inherited ACL that grants only the user, set by Meta-Harness on `connection.json`, the data folders, an agent's memory and its instructions; T3 Code and the agents it starts run in one job object, without which T3 does not start, so stopping the service ends them all. On macOS and Linux, T3 runs in its own process group, which stopping the service ends. The Codex login is linked into the harness home with a symbolic link where Windows allows one, else a hard link, which a login file replaced by Codex no longer follows (accepted risk: the person signs in to Codex again).

### Pairing and revocation

[Remote access](meta-harness/README.md#remote-access-and-host-links) defaults off, persists across restarts and disconnects callers when disabled. The listener binds only Tailscale addresses, retries failed startup binds every 30 s and relies on Tailscale alone for encryption. T3 peer traffic goes directly over Tailscale HTTPS. Remote access admits only paired tokens, with 32 simultaneous handshakes, 30 s pings and disconnect after 90 s silence.

- At most five single-use codes live for five minutes each. Verification uses constant-time comparison of SHA-256 digests stored for codes and tokens. Unique pairing names use T3 trimming and at most 64 characters. The [T3 client](meta-harness/meta-harness-core/src/t3/cli.rs) passes T3's link code through stdin.
- `meta host add ADDRESS` reads the pairing code at a prompt without echo or from standard input and refuses it as an argument, so neither process listings nor shell history hold it (ADR-0325).
- Device tokens grant the API except remote access controls, pairing codes and host links. Liquid stores one per host address in the OS keychain only. Host tokens permit only T3 pairing codes and, for a moved thread of the paired host, the transfer of a persistent agent or a capability set and the question whether that agent arrived. Outgoing host tokens reside in the owner-only store.
- The receiver caps each invitation (default `auto`). Callers may request less. T3 codes carry only the needed scopes. Full access adds settings and source-control writes. Link MCP tokens reach only `/mcp`. No access level grants terminal, filesystem or relay scopes. Below full access T3 restricts work to threads started by that link (`linkOrigin`).
- The receiver pins the first T3 pairing name and rejects changes. T3 labels use `T3 Code · <linking environment name>`, trimmed and cut to 100 UTF-16 units. Collisions with current or retained labels get the next free suffix (` 2`, ` 3`, …). The linking host uses that label. On open, duplicate labels are renamed once. Existing sessions retain old labels until relink. Old labels stay recorded until revocation.
- Each [revocation](meta-harness/meta-harness-core/src/hosts/links.rs) invalidates all T3 linking codes issued by Meta-Harness and prevents new issuance only while it runs. It terminates `mcp-client` sessions without a remaining host label, including decoys, legacy unlabeled pairings and outside MCP agents. It also ends sessions under the revoked host's current and old labels even if shared. T3 cleanup comes first. On failure the host stays paired for retry. Success ends open client connections, rejects the token and blocks further T3 requests on ended sessions.
- **Accepted risks (ADR-0353).** Revoking either host with overlapping historical labels may sign out both. Until old sessions end, a renamed host can be indistinguishable from the current holder. A hostile host can use another paired host's label and survive until that host is revoked. That other host may then carry the hostile host's moved threads, still subject to the invitation cap. Outside MCP agents lose their sessions on every revoke.
- Removing a link on the linking host ends its T3 session if the peer answers. Otherwise revoke that session in the peer's Sharing & access.

### Configuration and installation

Configuration proposals require approval before taking effect. SQLite keeps an append-only log of proposals, approvals and rejections. Any client running as the service user or a paired device can approve. A same-account agent can approve its own changes, alter the store or edit harness homes directly. Logs use pairing names for devices and unverified self-reported names for local clients.

MCP `env` and `headers` values stay on the host. Only the local owner can set them through stdin to `meta config mcp set-env` or `meta config mcp set-header`. Paired devices and linked hosts cannot. Storage separates them from revisions, proposals and logs. A change to the bound target (`url` or `command` with `args`) drops them here and in T3, unless it only moves the exact version of the same `npx` or `uvx` package. **Accepted risk.** Whoever may edit the Workspace can pick another version of that package, which then receives the values. API responses, errors and debug output omit values. T3 also keeps them, one owner-only file each in its secret store inside the owner-only data folder, and its settings and API show them only as redacted. An MCP server's process sees its own values. Liquid rejects values under `env` and `headers` in MCP Code Blocks, checking parsed values and scanning tokens so repeated keys cannot hide them. This guards against accidents only. Meta-Harness enforces separation.

**Accepted risk.** T3 does not bind a stored value to its target. Whoever may write T3's settings can replace an MCP server's values, or point it at another `url` or `command` and keep a value, which then goes there: a host linked with Full access, or a Full access agent through T3's `t3_mcp_server_update`. Neither sees the value in T3's settings. Meta-Harness writes its own target back when it starts and whenever a Capability, value or proposal is applied.

T3 replaces `${NAME}`, `${NAME:-default}` and `${env:NAME}` in an MCP server's `command`, `args`, `url` and values with variables of the service or of the user's login shell. A followed Workspace, whose MCP commands run as the user anyway, can so send any of them to an address. T3 leaves out a server naming an unset variable without a default.

Once a day the host's own npm or uv looks up the newest version of each package an MCP server pins (`npx pkg@1.2.3`, `uvx pkg==1.2.3`). This is on by default. Paired devices may switch it, and while it is off no process starts. Meta-Harness passes only package names, npm and uv add their user agent (their version, the system and, from uv, the Python version) and the registry's own login. They ask the registry the host's user configuration or the service's environment names, which is npmjs.org or PyPI when neither names one. Project configuration does not apply. After an error Meta-Harness reports that it could not check and asks no other registry. It asks for no package whose MCP server names `npm_config_*` or `UV_*` variables. Names and answers are checked before use, no shell runs, nothing is installed or built, and each lookup ends after 30 s or 4 MiB. A version found changes nothing until a person keeps it. The first `npx` or `uvx` command a person gives a new MCP server in Liquid's form is looked up the same way, unless the check is off, and its current version is written into the command.

**A capability set chooses what a thread gets. It is no sandbox and no permission.** On a host that takes sets, in sessions that Meta-Harness starts or switches:

- T3 neither starts nor offers an MCP server that is off for the thread. Claude Code and Codex do not list a Skill that is off, to the model or in the slash menu. A missing or unknown set gives No set, never the Default set.
- **Accepted risks.** An agent can still read a hidden Skill's files, run its scripts and use any CLI, login, file or network its account reaches. It can run a switched-off server's command itself, without the values stored on the host. With T3's own tools, or by editing T3's settings or the store as the same account, it can add or switch on servers. A repository's own servers, Skills and instructions and T3's built-in tools stay outside sets.
- A linked host names the set and changes of a thread it moves here. The receiver takes them only from a host following the same Workspace, and only for entries it holds itself.

**A set can also limit an MCP server to tools the server marks as only reading, or to chosen tools.** Threads whose set does so reach it only through a relay, a process of `meta`:

- The relay leaves the other tools out of the agent's list and refuses calls to them. It asks the Meta-Harness service for the thread's choice at every list and call. Without a thread id, a known thread or an answer within 5 s it offers no tool and does not start the server. Tool names and descriptions are untrusted: length-limited, without control or direction characters, shown as plain text. A description or look-up error that repeats a value stored on the host is replaced.
- This holds in Claude Code and Codex. A thread that T3 made from another (subagent, `create_threads`, fork) gets its maker's choice, or no tool of that server if the maker is unknown, also when T3 made it before the limit. Agents that do not tell a server which thread asks (Cursor, OpenCode, perhaps others) get no tool of a server while any set limits it.
- A server that signs in with OAuth cannot be limited. A set that limits it anyway leaves it out. While one does, the server's own T3 entry stays the relay, and sets with all its tools use a second, direct entry whose name belongs to the sets that limit the server: an old switch, also one a sub-agent copies in the middle of a turn, never opens it. Agents keep sign-ins by server name, so each such entry needs its own sign-in. Meta-Harness knows this from the server's first refusal, until a look-up lists its tools or its command, URL or values change. A list or refusal counts only for the definition and values that were asked.
- **Accepted risks.** Only the server decides what it marks as reading; an unmarked tool counts as writing. Its resources, prompts and own requests to the agent pass. The relay sees all traffic and holds the server's values in its environment, readable by the same account. An agent that names another thread's id gets that thread's tools. A turn under way when the limit is set keeps the unlimited server until it ends. A server that ignores a closed input may outlive a relay killed by force on macOS or Linux.

A host rejects Capabilities outside its one followed Workspace. Configuration clients including paired devices may switch it. Checks on unsent Workspace text parse without execution or imports using isolated Python compilation from stdin, `node --check`, `bash -n` or PowerShell's parser. Each runs with a cleared environment and limits of 256 KiB input, 64 KiB output and 10 s. Parser flaws remain an accepted risk.

Approved MCP commands and skill scripts run as the user when invoked. Meta-Harness never changes or removes MCP servers and switched-off Skills a person set in T3; a block with the same MCP server name fails, and a set turns on neither, judged by T3's settings when Meta-Harness last wrote them. It manages separate Claude Code and Codex homes, isolating personal configuration while retaining host-local logins without copying. Codex follows links to the user's `auth.json` and `auth.lock`. Claude Code gets `CLAUDE_SECURESTORAGE_CONFIG_DIR` pointing to the personal configuration folder (empty for default). If that unpublished setting disappears, Claude Code requests a new login in the managed home. Credentials never leave the host.

The login service runs `meta serve` with the installing shell's `CODEX_HOME`, `CLAUDE_CONFIG_DIR` and only absolute directories from its `PATH`. The [verified archive](#download-trust) installs unchanged pinned T3 without administrator rights. Install, upgrade and uninstall reject data folders inside the installation. Uninstall retains data. A mismatched service file or failure to stop the service (except when unloaded) prevents removal. Failed replacement restarts the previous service and reports failures.

## Liquid workspace access & external-agent edits

The [Workspace core](liquid/liquid-core/src/mutation.rs) enforces these rules on Liquid data.

- **Writes.** A single pipeline checks permissions, validates, applies atomically and records each Action with actor, origin and permission result. No other document write path exists. The owner has Can manage. Agent profiles default to Can edit and must act for that owner within intersected authority. Copying or placing content (DuplicateTable, AddTableView, SetViewTable, CopyBlock, InsertTemplate, CreatePageFrom) requires Read on what the agent copies or displays.
- **Review.** Sensitive and propose-only agent changes wait for someone with Approve to approve or deny. Liquid holds all writes from one App action in a single Proposal. Approval revalidates current state and records one Action naming agent and approver. A person's changes never wait.
- **Automations.** Owner changes, clicks and Tests start runs. Known implementation gap against ADR-0317: an authorized agent's row write can also start a matching Automation. Liquid refuses runs outside the Automation's Role (default Can edit) and records each run as one Action naming the Automation and Role. Protected Tables, Pages and Sources accept only their chosen change Roles. Reading still follows Area rights.
- A value derived from a Table or Source the caller cannot read is hidden in every read path, and sorting or filtering by it is refused.
- **[Delete for good](liquid/liquid-core/src/purge.rs).** This requires Manage and removes earlier Page or Table versions with deleted Blocks, Rows and Views, or a deleted Table document, plus files no remaining document references. SQLite overwrites freed pages. If the database log cannot be cleared, Liquid reports that the log still holds the content. History entries lose affected content including old Page titles. The purge entry is permanent. A deleted Table name remains only in Workspace document history, earlier Page titles only in Area document history. This covers one device only.
- **Channel.** While a Workspace is open, `liq` uses its owner-only socket (0700 folder, 0600 socket). Liquid rejects other users, caps requests, responses and clients, and removes the socket on close. Each call acts as its thread's agent under the intersection of profile Role, grant Role and Area, and the person's authority. Without a matching live [grant](liquid/liquid-core/src/agent_grant.rs) nothing changes. Liquid asks once and never re-prompts a denied thread. Requests, grants and Proposals name the environment ID of this computer's agent host beside the thread ID, so a grant counts, and a card shows, only for that thread on that host. Until Liquid knows the host, calls are refused as busy. Grants and denials from before this leave when the Workspace opens, so those threads ask again. A call under another profile than the grant's is refused and keeps the grant unchanged.
- **Accepted risks.** Grants bind the host and thread IDs, so any same-account process knowing a thread ID can use its grant. A grant without expiry remains valid until revoked or a listing of its host taken after approval no longer shows the thread live (archived or deleted).
- An agent binds a draft's connection only to a Table it can read, and the binding takes effect only when a person applies the draft, as one Action. A draft applies only after its check is recorded.
- Agents can never change Liquid's History or versions: they cannot undo, revert, restore, purge, keep an agent's change to review or apply versions.
- **Capabilities.** Each apply sends the three [Liquid agent skills](liquid/liquid-cli/skills) to following hosts, overwriting local edits without asking. None arrive before first apply. The bridge refuses edits. For other Capabilities the host compares and writes atomically, reporting intervening changes as differing unless the person explicitly chooses overwrite. Liquid receives MCP keys without values.
- **Conversations on a Page.** A Page stores a thread's agent host address and environment ID, its thread ID and last seen title, never messages. The reference grants nothing: only the device's own link to the host opens the thread. Agents and Apps read kind and title alone, place or change the Block only with the Page rights of any other Block, and start no thread through it. **Accepted risk** — everyone who can read the Page's document can read the host's address and the title.
- **Thread links.** Any program or web page can hand macOS a `liquid://` link, so it is untrusted. From outside, Liquid takes only `liquid://thread/` with two or three IDs of at most 200 characters (letters, digits, `.`, `_`, `:`, `-`), 1,024 characters in all; a query, fragment or anything else is refused with a notice. The link selects a thread on an agent host this device is already connected to and shows it, which marks it read as a click does. The caret never moves into that thread's composer. Once the person types or selects something, or 3 seconds pass, a link that still waits for its host or thread only offers the thread in a notice. It never sends, approves, runs, connects to an address, adds a host or changes a setting. A copied link holds only those IDs, no address, title, path or token. Accepted risk: whoever sees it learns these random IDs, and a link can bring Liquid to the front.
- **Sources.** Read-only, 50 MiB per file. Liquid refuses paths resolving outside the folder after following symlinks. Paths stay local, outside documents and Action records. Only Open in default app and Show in Finder hand files to the OS. A same-account process can swap a file after validation and before read (accepted risk).
- **Storage.** [SQLCipher](docs/concept/liquid-client-architecture.md#storage) encrypts each SQLite replica including Media Block and file-cell attachments. Keys stay in the OS keystore. Only Save as… writes plaintext where chosen. Liquid never opens attachments in another app. Only the OS renderer (PDFKit on macOS) parses PDFs, in Liquid's key-holding process. No third-party PDF engine ships.

### Private texts

Liquid keeps stashed prompts with their files, recent searches and unsent line comments as private texts: one file each in `private-text` of its settings folder. AES-256-GCM (AWS-LC) seals each with a fresh random nonce per write and its name as associated data; the 256-bit key is an entry of its own in the OS keystore.

- **Protects** content on the disk, in backups and from other accounts, and detects a changed, foreign or swapped file. Liquid shows none of such a file, renames it to `….unreadable-<n>`, says so and starts that text empty. Writes replace a file whole. Only the owner may open folder and files, on Windows by the access list Meta-Harness sets on its own data too.
- **Does not protect** against programs of the same account ([account risk](#accepted-account-risk)): they can delete a file or put back an older one unnoticed, and read the texts in Liquid's memory. Names, sizes, number and times of the files stay visible. Deleting a file does not erase it from backups or the drive, the earlier plaintext comments included. Losing the key loses the texts.
- **Without the keystore** Liquid writes no private text and never falls back to plaintext. ⌘S refuses and leaves the composer as it is; searches and comments stay in memory, and notices say that the comments last only until Liquid quits and that cleared searches may come back.
- **Limits.** 100 prompts, 100 MB per prompt with its files and 200 MB together; at a limit ⌘S refuses and drops nothing. Unsent line comments take 4 MB together; beyond that the last saved copy stays, without those sent or discarded since, and a notice says that the newest last only until Liquid quits. One Liquid session at a time holds the folder.

### Accepted account risk

Watershed adds no harness sandbox. Agents inherit the installation account's reach, including deletion or damage to Liquid data on that account. macOS Keychain releases the replica and private text keys only to Liquid. Linux Secret Service and Windows Credential Manager allow any program of the user. For separation, link a VM, container, separate account or another computer as agent host.

## Liquid App Runtime

Only the App worker executes App code. It refuses code without a declared Confinement. The shipped worker rejects `unconfined-for-tests`. Only test builds enable that Cargo feature through dev-dependencies. Linux and Windows lack confinement, so product builds cannot run Apps there.

- On macOS, [Seatbelt](liquid/liquid-app-runtime/src/sandbox.rs) via `/usr/bin/sandbox-exec` denies by default. It permits only worker execution, `sysctl-read`, reads of the root entry, worker, `/System` and `/usr/lib`, and executable mappings from those last two trees. No file writes or network.
- Imports resolve only to App files and `liquid:app`. No host API, including `fetch`, `require`, `process`, `std` or `os`.
- Calls get fresh JavaScript contexts. Each open App view retains a private context across renders. The worker and build cache persist across calls without sharing JavaScript state.
- Memory, CPU time, stack, message size and wall time limits stop code with errors naming the limit. The host kills unresponsive workers.

**Accepted risks.** Confinement bounds exposure to memory-safety flaws in QuickJS-NG's C code. Startup needs root directory access, revealing names in `/` without granting access to their contents.

## Liquid Browser tab

The macOS Browser uses WebKit via `webview_flutter_wkwebview`.

- **Navigation.** Only HTTP, HTTPS and `about:blank` load. Non-address text goes to the search engine chosen on this device, DuckDuckGo by default. A clicked link opens in the default browser unless the person chose the Browser tab. Open in system browser passes only HTTPS or loopback HTTP to macOS. Remote localhost uses the thread's [preview relay](#preview-relay) on the same port, excluding other hosts' loopback.
- **Channels.** All frames, including cross-origin frames, receive `LiquidKeys` and `LiquidPick`. The former accepts six fixed messages up to 16 characters for zoom, find, refresh and address focus. The latter accepts only selections and cancellations, dropping messages over 300 KiB before decoding. Both ignore other input. Pages affect only their tab and cannot access the bridge, Workspace or keys.
- **Scripts.** Fixed scripts set CSS zoom without reading text and select Find matches using a JSON string literal query, returning only count and position. A fixed main-frame script forwards unhandled ⌘=, ⌘+, ⌘-, ⌘0, ⌘F, ⌘R and ⌘L via `LiquidKeys` and marks them handled to prevent duplicate menu actions.
- **Annotate.** A fixed main-frame script runs only in pick mode until the pick ends, the tab leaves the screen or another document loads. It outlines hovered elements, selects by click or region and draws marked regions and strokes. Liquid selects tools by fixed name and the script reads no page data beyond the selection fields below. Only 16 CSS properties can change, with values up to 200 characters. The script reports earlier computed values and restores original inline styles on exit.
- **Selection data.** `LiquidPick` receives the tool, element tags, first 500 HTML characters including attributes, CSS selectors, 20 computed properties, element, region and stroke boxes, style changes and page title. The script neither draws nor handles comments, Attach or Send.
- **Validation.** Liquid accepts only well-formed selections during picking, with finite box coordinates, up to 50 elements, 100 regions, 100 strokes and 200 allowed style changes. It limits tags to 255 characters, HTML previews and styles to 4,000 and selectors to 2,048. It truncates titles to 2,048 characters, rejects page submissions and other messages, and uses its own navigation address.
- **Confirmation.** Liquid docks the comment box at bottom right independently of page input. Each element shows its tag and up to 60 characters of text from its preview. Agents receive the reported HTML (normally 500 characters, up to 4,000 accepted). Only the person's Attach, Enter or Cmd/Ctrl+Enter creates or sends a chip, disabled until the current selection has been shown for 300 ms to prevent last-moment substitution.
- **Capture.** Attach and Send request a WebKit image while marks remain visible, with 20 points around targets clipped to the viewport. The image stays with the thread-bound chip. Only on send does Liquid upload it under the annotation name, referencing it only when attached. The chip leaves the composer during send. Failure discards the image and returns the chip to the original thread.
- **Storage.** All Browser tabs share Liquid's default persistent WebKit cookies, local storage and caches across launches. Clear cookies, Clear cache and Hard reload (cache first) affect that store. Flutter keeps no web storage. The replica, key and device tokens stay outside WebKit.
- **Local records.** Liquid settings store plaintext `browser_history.json` per agent host and project, up to 50 pages each for 20 projects (addresses ≤2,048 characters, titles ≤512). Only clicking Capture screenshot saves a visible-page PNG to `browser-artifacts` there. Liquid never deletes these files.
- **Inspection.** Open DevTools lets Safari Web Inspector read and change the page until its view closes. Appearance changes macOS view appearance without reading page data.

### Server browser tabs

Meta-Harness uses its T3 session to list, open, close, adjust, resize and stream tabs on the thread's host for preview relay callers only. Linked hosts have no access.

- The [viewer](meta-harness/meta-harness-core/src/service/browser.rs) allows 16 views per connection and 16 unread frames per view. T3 waits for each frame's acknowledgement. Besides binary frames, only 12 T3 viewer message types pass downstream and 15 input types upstream, each ≤64 KiB.
- T3 accepts input only from the controlling viewer. While a person holds control via Take control, T3 refuses agent actions. Only then does Liquid send keys, mouse, wheel and pasted text or write page-copied text to the local clipboard. Liquid opens no downloads, file choosers, popups or sign-in dialogs and sends no credentials.

**Accepted risks.** Local pages reach local loopback services. Relayed pages reach their host's named port. Server pages reach their host's services and receive all typed input, including passwords. Pages cannot send Meta-Harness's bearer token. Attaching or sending annotations exposes selected HTML, selectors, computed styles, page title and a marked screenshot to the agent, accepting prompt-injection risk. Local pages run JavaScript in WebKit updated with macOS. Package defaults govern popups, downloads, permission requests and certificate prompts because Liquid supplies no handlers.

## Liquid HTML renders

Meta-Harness reads agent `html_render` pages from T3's asset route as inline `text/html` attachments ≤25 MiB (`ThreadCall::HtmlRenderPage`). Liquid uses a separate WebKit view via `webview_flutter_wkwebview`.

- Loading without a base URL (`WKWebView.loadHTMLString(_:baseURL: nil)`) gives `about:blank` an opaque `null` origin. Native checks confirm no cookies and `SecurityError` on `localStorage` and IndexedDB. Browser and Liquid data remain inaccessible.
- Liquid blocks subsequent navigation, including links, forms and redirects, and handles no popups, downloads or permission requests.
- The sole inbound channel `LiquidRenderSize` accepts only finite heights up to 1,000,000 pixels. Liquid sends its theme via `host-context-changed`.

**Accepted risks.** Renders can run JavaScript, fetch network resources and mislead users. They see no Liquid or T3 credentials.

## Pull request artifacts

An artifact is a report a pull request's checks or author published on GitHub, so its text and page are untrusted. Liquid stores and downloads nothing: Meta-Harness reads text up to 65,536 characters and pages up to 2 MiB through T3 and leaves out what is larger.

- A page shows as source first. It renders only when the person chooses Preview, and shows as source again after leaving the tab.
- The preview is a separate WebKit view on an opaque `null` origin, with the page in a frame sandboxed to scripts. Its Content Security Policy admits only inline scripts, inline styles and embedded images and fonts, so the page loads nothing from the network and submits no form. Liquid blocks every navigation and gives the page no channel back.

**Accepted risk.** A previewed page can show misleading content inside its frame.

## Supply chain

Dependency policy requires minimal dependencies, exact pins and committed lockfiles. CI runs `cargo audit` (RustSec), `cargo deny` ([licenses, bans, sources and advisories](deny.toml)) and `pnpm audit`. Build scripts and procedural macros execute during compilation. Isolation must limit damage regardless of language.

TLS: rustls uses its aws-lc-rs provider, which compiles AWS-LC from the `aws-lc-sys` crate and offers hybrid X25519MLKEM768 post-quantum key exchange first by default. [The Cargo configuration](.cargo/config.toml) sets `AWS_LC_SYS_USE_SYSTEM=0`, so a build never links an AWS-LC it happens to find on the machine. The `ring` provider is not used: rustls 0.23.48 deprecates it, and it has no post-quantum key exchange.

Liquid builds libghostty from source (`source: compile`), never prebuilt. Both libghostty and flterm are pre-1.0 with one maintainer each. CI verifies the Zig 0.16.0 archive SHA-256 and pinned Ghostty commit SHA. Local builds verify neither, using `zig` on PATH and source from `GHOSTTY_SRC`, a root `ghostty/` checkout or GitHub archive.

Every dependency addition or pin change, including Dependabot, checks the new version before merge and states the result in the PR. The review covers the real upstream behind registry links, release-line support, maintainers, releases, platform bug responses and RustSec, GHSA, OSV and upstream advisories, including for vendored C libraries.

[Dependabot](.github/dependabot.yml) groups weekly Cargo, pub, npm and GitHub Actions updates at least three days old. The monthly audit extends beyond automation.

- **Builds.** Both `rust-toolchain.toml` files, Flutter in `liquid/app/pubspec.yaml`, `.node-version`, pnpm, [CI tools and downloads](.github/workflows/ci.yml) including flutter_rust_bridge codegen, [T3](meta-harness/t3.lock) and its declared Node version.
- **Native dependencies.** Vendored C including SQLCipher and OpenSSL, [third-party material](THIRD_PARTY_NOTICES.md), Bubblewrap and `sandbox-exec`. For libghostty, flterm and Zig, include pins, checksums, releases, advisories and maintainers.
- **Upstreams.** Verify identity, maintainer concentration, releases, platform bug responses and upstream-only advisories for untrusted input parsers, cryptography and native code.
