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

- **Checkpoints:** T3 stores each turn's files as commits under `refs/t3/` in the project's repository and restores files only for a session in its own worktree, which T3 keeps under its data folder.
- **Writes:** T3 runs the host's `git`, its hooks and the provider login it finds (for GitHub, `gh`'s token); Watershed never reads these credentials. Commit, push, pull request, its Ready, Merge, auto-merge and Revert actions, comment edits, review guides, and publish run only on the person's action; a merge or auto-merge names the head commit it was shown for whenever the host reported one. T3's background fetch updates remote-tracking branches.
- **Pull request and issue prompts:** Ask, Explain, Fix, Fix findings and Add to chat put the pull request's title, link and branch names, its conversations, review remarks and failing checks into the composer for the person to send, so that text is a prompt-injection surface the person accepts by sending. From issue does the same with an issue's key, title, link and text, framed as untrusted data.
- **Pending line comments:** kept in plain text in `pull_request_drafts.json` in Liquid's settings folder until sent or discarded, the newest pull requests within 60 KiB.
- **Text generation model:** a blank commit message, a pull request's title and description and a new branch's name are written by T3's source control writer model when the person set one, else by the text generation model the person chose (ADR-0294, ADR-0350); a session's title is written by the text generation model, and a review guide by T3's review guide model, which reads the pull request's change. The text those writers read, such as the staged changes and the branch's commits and diff, goes to that model's provider, whichever provider the session uses.

## Meta-Harness agent sessions

Meta-Harness starts pinned T3 on 127.0.0.1 with telemetry and `t3 connect` activity publishing off. It issues a local, unlogged owner bearer token per connection. HTTP reads of T3 `/api` routes (file previews, PR diffs) send it only to that loopback origin, without proxies or redirects. One service owns T3's data folder. Before launch it stops the process in `server-runtime.json` only if still running the pinned `t3 serve`.

T3 Permissions governs unattended actions. Full access, T3's default, gives agents and tools the user's OS permissions. Liquid's queue holds at most 256 unconfirmed events and 256 waiting, merging only below 256 unconfirmed. Overflow drops waiting streaming text and reloads the Chat from a snapshot. **Accepted risk** — counts do not bound bytes. Huge events from a trusted agent can exhaust memory.

Liquid spells out characters that could hide or reorder content (e.g. `<U+202E>`) in tool names and targets, approval prompts, reasons, options and warnings, questions, headers, options and descriptions, secret request labels, reasons, field labels and placeholders, thread details and Git dialog names, titles and statuses, Diff and PR filenames and patch lines, PR timelines, review comments and guides, and issue bodies, comments and events. Edited PR comments restore those characters on write. Thread details links open in the default browser only over HTTPS or loopback HTTP.

Composer attachments cross the service socket as one base64 message to T3's loopback upload route. T3 allows 100 per message, 10 MB per GIF, JPEG, PNG or WebP image and 50 MB per other file. T3 stores bytes and removes stale unsent uploads. Liquid keeps bytes only in memory until upload or removal. Discard deletes uploaded files from T3. Neither Liquid nor Meta-Harness logs contents.

Secret answers pass through Liquid and Meta-Harness to T3's secret store. Both intermediaries hold values only in memory until sent and exclude them from storage, logs and errors. Remote answers use paired connections encrypted solely by Tailscale.

The Files tab previews an image or PDF from the bytes T3 serves for that checkout file at its asset route, which Meta-Harness reads over the same loopback HTTP path. Those bytes cross the service's socket and Liquid holds them in memory only, writing no copy. Liquid's Files panel "Save file" writes an unencrypted copy of the checkout file into Downloads, under the file's name, without asking; Watershed never sends it anywhere. A notebook's HTML output keeps only T3's allowed tags and attributes, with images only as PNG, JPEG, GIF or WebP data, and shows in a WebKit view with page scripts off, a content policy that loads nothing but inline styles and those images, and no navigation. For a thread on another host, Open in editor and the Files panel's open button hand macOS a link with a fixed editor scheme (VS Code family, Zed or JetBrains Gateway) that names the SSH address T3 reports for that host; Meta-Harness keeps only Tailscale or mDNS addresses whose host is letters, digits, dots and dashes and whose user may also hold underscores, neither starting with a dash, and the editor, not Liquid, makes the SSH connection with the user's own keys.

Export record writes prompts, tool output and per-turn changed paths and line counts to a new Downloads folder with user permissions. It copies no project file contents. Files remain unencrypted and local. The record may be incomplete.

Agents can modify any user-writable file including shell profiles, launch agents and Git settings. Diff covers only T3 checkpoints. Hiding whitespace can hide semantic changes such as Python indentation.

Only local bearer clients and paired devices may run agents through the Meta-Harness API, open thread terminals or use preview relays. Linked hosts cannot use these calls. Terminals run the host shell with user permissions. Liquid and Meta-Harness neither log nor store terminal bytes. T3 keeps output in its logs folder until close, then deletes it.

### Preview relay

- T3 tunnels one port per thread to that thread's own host loopback (127.0.0.1 then ::1), excluding T3's port. The host rejects other ports and limits each client to 32 simultaneous connections across previews and 64 KiB per write. At 16 unread chunks of up to 16 KiB, the relay pauses the tunnel without truncation.
- To preserve `http://localhost:PORT`, Liquid holds both 127.0.0.1 and ::1 on the same port for the relay's lifetime. It refuses to start if 0.0.0.0, ::, ::1 or 127.0.0.1 is taken there. No other listener can bind those exact loopback addresses while held.
- Local listeners require Liquid's account on macOS (`lsof`) and Linux (`/proc`), refusing unknown accounts. Other platforms omit that check. Same-account processes and browser pages can reach the listener. Watershed does not authenticate the development server.
- Relays end on disconnect, five minutes without bytes in either direction, Browser tab close or departure from the thread, or session drop. Neither Liquid nor Meta-Harness logs relay bytes, paths or addresses.

### Host moves and persistent agents

T3 owns thread handoff, refusal and recovery. Departed threads are read-only at source. [Persistent agent transfer](meta-harness/meta-harness-core/src/service/carry.rs) follows T3 departure over the host link.

- The source serializes the copy with Meta-Harness edits so it includes every accepted source change. It refuses edits during pending, departing and departed moves until permanent failure or removal. After the receiver acknowledges the memory folder and routines, the source retries agent removal until it succeeds and retains the old memory folder.
- The receiver requires a thread from the paired T3 environment and an origin session among that host's own live T3 `mcp-client` sessions under its current or retained old label. If the thread already has an agent, the receiver refuses adoption unless acknowledging the same move again without changes. The invitation caps agent permissions and each routine's runtime mode. Only receiver-defined routine fields survive.
- Unreachable receivers and lost answers trigger retries for that move after 1 s, doubling to 5 min until acknowledgement, replacement or shutdown. Unreadable memory (including over 100 MiB), refusal, missing link or ended origin session (revoked, expired or replaced on relink) fail permanently. The log records failure and the source agent becomes editable and removable again.
- Restart re-arms unfinished pending or departed moves. Permanently failed copies get one attempt with edits blocked only during that attempt. Failure to connect ends it, but a lost answer triggers normal retries.

A persistent agent may edit its name and `instructions.md` in its owner-only memory folder and its thread-bound T3 routines. After a scheduled or webhook turn, Meta-Harness rolls these configuration changes back and holds them in Chat for approval or discard. Person-initiated turns, including mentions, show changes with Undo.

**Accepted risks.** An agent acting as the user outside Meta-Harness can bypass review. Content read during a person's turn can induce unwanted changes. Held changes take effect until turn end and a new routine could run once. Attribution uses the last completed turn, even for external edits to `instructions.md`, so those too may be held after a routine.

## Meta-Harness service and configuration

One service owns each data folder and listens on 127.0.0.1. Only admitted callers may send service socket messages, up to 176 MiB. T3 binds loopback and publishes via Tailscale Serve HTTPS when installed. Local service access requires a fresh 256-bit random bearer token each start, never logged, in owner-only `connection.json` with the address. At most 32 handshakes run concurrently. Other accounts can reach the port but lack the token. Web pages cannot set its header. Every same-user process, agents included, can read it and act as the user.

On Windows, owner-only means an explicit, non-inherited ACL that grants only the user, set by Meta-Harness on `connection.json`, the data folders, an agent's memory and its instructions; T3 Code and the agents it starts run in one job object, without which T3 does not start, so stopping the service ends them all. On macOS and Linux, T3 runs in its own process group, which stopping the service ends. The Codex login is linked into the harness home with a symbolic link where Windows allows one, else a hard link, which a login file replaced by Codex no longer follows (accepted risk: the person signs in to Codex again).

### Pairing and revocation

[Remote access](meta-harness/README.md#remote-access-and-host-links) defaults off, persists across restarts and disconnects callers when disabled. The listener binds only Tailscale addresses, retries failed startup binds every 30 s and relies on Tailscale alone for encryption. T3 peer traffic goes directly over Tailscale HTTPS. Remote access admits only paired tokens, with 32 simultaneous handshakes, 30 s pings and disconnect after 90 s silence.

- At most five single-use codes live for five minutes each. Verification uses constant-time comparison of SHA-256 digests stored for codes and tokens. Unique pairing names use T3 trimming and at most 64 characters. The [CLI](meta-harness/meta-harness-cli/src/hosts.rs) takes the invitation as an argument visible to process listings and potentially shell history. The [T3 client](meta-harness/meta-harness-core/src/t3/cli.rs) passes the separate T3 code through stdin.
- Device tokens grant the API except remote access controls, pairing codes and host links. Liquid stores one per host address in the OS keychain only. Host tokens permit only T3 pairing codes and persistent agent transfer for the paired host. Outgoing host tokens reside in the owner-only store.
- The receiver caps each invitation (default `auto`). Callers may request less. T3 codes carry only the needed scopes. Full access adds settings and source-control writes. Link MCP tokens reach only `/mcp`. No access level grants terminal, filesystem or relay scopes. Below full access T3 restricts work to threads started by that link (`linkOrigin`).
- The receiver pins the first T3 pairing name and rejects changes. T3 labels use `T3 Code · <linking environment name>`, trimmed and cut to 100 UTF-16 units. Collisions with current or retained labels get the next free suffix (` 2`, ` 3`, …). The linking host uses that label. On open, duplicate labels are renamed once. Existing sessions retain old labels until relink. Old labels stay recorded until revocation.
- Any [revoke](meta-harness/meta-harness-core/src/hosts/links.rs) blocks new linking codes, ends every T3 linking code Meta-Harness issued and terminates `mcp-client` sessions without a remaining host label, including decoys, legacy unlabeled pairings and outside MCP agents. It also ends sessions under the revoked host's current and old labels even if shared. T3 cleanup comes first. On failure the host stays paired for retry. Success ends open client connections, rejects the token and blocks further T3 requests on ended sessions.
- **Accepted risks (ADR-0353).** Revoking either host with overlapping historical labels may sign out both. Until old sessions end, a renamed host can be indistinguishable from the current holder. A hostile host can use another paired host's label and survive until that host is revoked. That other host may then carry the hostile host's moved threads, still subject to the invitation cap. Outside MCP agents lose their sessions on every revoke.
- Removing a link on the linking host ends its T3 session if the peer answers. Otherwise revoke that session in the peer's Sharing & access.

### Configuration and installation

Configuration proposals require approval before taking effect. SQLite keeps an append-only log of proposals, approvals and rejections. Any client running as the service user or a paired device can approve. A same-account agent can approve its own changes, alter the store or edit harness homes directly. Logs use pairing names for devices and unverified self-reported names for local clients.

MCP `env` and `headers` values stay on the host. Only the local owner can set them through stdin to `meta config mcp set-env` or `meta config mcp set-header`. Paired devices and linked hosts cannot. Storage separates them from revisions, proposals and logs. A change to the bound target (`url` or `command` with `args`) drops them. API responses, errors and debug output omit values. Rendered `mcp.json` and `config.toml` contain them inside the owner-only folder. Liquid rejects values under `env` and `headers` in MCP Code Blocks, checking parsed values and scanning tokens so repeated keys cannot hide them. This guards against accidents only. Meta-Harness enforces separation.

A host rejects Capabilities outside its one followed Workspace. Configuration clients including paired devices may switch it. Checks on unsent Workspace text parse without execution or imports using isolated Python compilation from stdin, `node --check`, `bash -n` or PowerShell's parser. Each runs with a cleared environment and limits of 256 KiB input, 64 KiB output and 10 s. Parser flaws remain an accepted risk.

Approved MCP commands and skill scripts run as the user when invoked. Meta-Harness manages separate Claude Code and Codex homes, isolating personal configuration while retaining host-local logins without copying. Codex follows links to the user's `auth.json` and `auth.lock`. Claude Code gets `CLAUDE_SECURESTORAGE_CONFIG_DIR` pointing to the personal configuration folder (empty for default). If that unpublished setting disappears, sign in once in the managed home.

The login service runs `meta serve` with the installing shell's `CODEX_HOME`, `CLAUDE_CONFIG_DIR` and only absolute directories from its `PATH`. The [verified archive](#download-trust) installs unchanged pinned T3 without administrator rights. Install, upgrade and uninstall reject data folders inside the installation. Uninstall retains data. A mismatched service file or failure to stop the service (except when unloaded) prevents removal. Failed replacement restarts the previous service and reports failures.

## Liquid workspace access & external-agent edits

The [Workspace core](liquid/liquid-core/src/mutation.rs) enforces these rules on Liquid data.

- **Writes.** A single pipeline checks permissions, validates, applies atomically and records each Action with actor, origin and permission result. No other document write path exists. The owner has Can manage. Agent profiles default to Can edit and must act for that owner within intersected authority. Copying or placing content (DuplicateTable, AddTableView, SetViewTable, CopyBlock, InsertTemplate, CreatePageFrom) requires Read on what the agent copies or displays.
- **Review.** Sensitive and propose-only agent changes wait for someone with Approve to approve or deny. Hold all writes of an App action as one Proposal. Approval revalidates current state and records one Action naming agent and approver. A person's changes never wait.
- **Automations.** Only owner changes, clicks or Tests start runs. Enforce the Automation's Role (default Can edit), refuse unauthorized runs and record each run as one Action by that Automation with its Role. Protected Tables, Pages and Sources accept only their chosen change Roles. Reading still follows Area rights.
- A value derived from a Table or Source the caller cannot read is hidden in every read path, and sorting or filtering by it is refused.
- **[Delete for good](liquid/liquid-core/src/purge.rs).** Manage required. Removes earlier Page or Table versions with deleted Blocks, Rows and Views, or a deleted Table document, plus files no remaining document references. SQLite overwrites freed pages. History entries lose affected content including old Page titles. The purge entry is permanent. A deleted Table name remains only in Workspace document history, earlier Page titles only in Area document history. This covers one device only.
- **Channel.** While a Workspace is open, `liq` uses its owner-only socket (0700 folder, 0600 socket). Reject other users, cap requests, responses and clients, remove on close. Each call acts as its thread's agent under the intersection of profile Role, grant Role and Area, and the person's authority. Without a matching live [grant](liquid/liquid-core/src/agent_grant.rs) nothing changes. Ask once and never re-prompt a denied thread.
- **Accepted risks.** Grants bind thread IDs, so any same-account process knowing one can use it. A grant without expiry remains valid until revoked or a host listing taken after approval no longer shows the thread live (archived or deleted).
- An agent binds a draft's connection only to a Table it can read, and the binding takes effect only when a person applies the draft, as one Action. A draft applies only after its check is recorded.
- Agents can never change Liquid's History or versions: they cannot undo, revert, restore, purge, keep an agent's change to review or apply versions.
- **Capabilities.** Each apply sends the three [Liquid agent skills](liquid/liquid-cli/skills) to following hosts, overwriting local edits without asking. None arrive before first apply. The bridge refuses edits. For other Capabilities the host compares and writes atomically, reporting intervening changes as differing unless the person explicitly chooses overwrite. Liquid receives MCP keys without values.
- **Sources.** Read-only, 50 MiB per file. Folder reads must resolve inside the folder after symlinks. Paths stay local, outside documents and Action records. Only Open in default app and Show in Finder hand files to the OS. A same-account process can swap a file after validation and before read (accepted risk).
- **Storage.** [SQLCipher](docs/concept/liquid-client-architecture.md#storage) encrypts each SQLite replica including Media Block and file-cell attachments. Keys stay in the OS keystore. Only Save as… writes plaintext where chosen. Liquid never opens attachments in another app. Only the OS renderer (PDFKit on macOS) parses PDFs, in Liquid's key-holding process. No third-party PDF engine ships.

**Accepted account risk.** Watershed adds no harness sandbox. Agents inherit the installation account's reach, including deletion or damage to Liquid data on that account. macOS Keychain releases the replica key only to Liquid. Linux Secret Service and Windows Credential Manager allow any program of the user. For separation, link a VM, container, separate account or another computer as agent host.

## Liquid App Runtime

The macOS app ships [liquid-app-runtime](liquid/liquid-app-runtime/src/sandbox.rs).

- App code runs only in the App worker, which its host starts with a declared Confinement; the worker refuses App code without one. On macOS the host confines it with Seatbelt through `/usr/bin/sandbox-exec`: deny by default; reads only of the root directory entry, the worker binary, `/System` and `/usr/lib`; executable mapping only from `/System` and `/usr/lib`; `sysctl-read`; no file writes, no network, and process execution only of the worker itself.
- App code has no host API: no `fetch`, `require`, `process`, `std` or `os`, and imports resolve only to the App's own files and `liquid:app`.
- Each App call runs in a fresh JavaScript context, so no state from an earlier call, by any caller, reaches a later one; an open App view keeps one JavaScript context for its own renders, which no call or other view shares; the worker process and its build cache stay up between calls.
- Memory, CPU-time, stack, message-size and wall-clock limits stop App code, and each error names its limit; the host kills a worker that does not answer in time.

Accepted risks:

- QuickJS-NG is a C engine, so a memory-safety flaw in it is possible. Confinement limits what such a flaw can reach (ADR-0339).
- Linux and Windows have no App worker confinement yet. The shipped worker refuses the `unconfined-for-tests` token; the token exists only in test builds (the `unconfined-for-tests` Cargo feature, which dev-dependencies enable), so no product build runs App code unconfined.
- The confined worker can list the names of the entries in `/`, because it must read that directory entry to start. It reads no file contents there.

## Liquid Browser tab

The macOS Browser uses WebKit via `webview_flutter_wkwebview`.

- It loads only `https`, `http` and `about:blank` pages and refuses any other navigation. Its JavaScript channels, `LiquidKeys` and `LiquidPick`, are injected into every frame, including cross-origin iframes. `LiquidKeys` accepts six fixed messages of at most 16 characters for zoom, find, refresh and the address field; `LiquidPick` accepts only the picker's selections and cancels, and drops any message over 300 KiB before decoding it. Each ignores anything else a page posts, so a page cannot call Liquid's bridge, Workspace or keys, and a page can trigger only zoom, find, refresh, focus on the address field and picks in its own tab.
- Text that is not an address is searched on DuckDuckGo, T3 Code's default engine, so that text reaches DuckDuckGo.
- Open in system browser hands only `https` and loopback `http` addresses to macOS.
- Zoom runs one fixed script in the page that sets its CSS zoom factor; it reads no page text.
- Find on page runs one fixed script in the page that selects matches and returns only the match count and position; the query reaches the page as a JSON string literal.
- **Annotate.** A fixed main-frame script runs only in pick mode until the pick ends, the tab leaves the screen or another document loads. It outlines hovered elements, selects by click or region and draws marked regions and strokes. Liquid selects tools by fixed name and the script reads no page data beyond the selection fields below. Only 16 CSS properties can change, with values up to 200 characters. The script reports earlier computed values and restores original inline styles on exit.
- **Selection data.** `LiquidPick` receives the tool, element tags, first 500 HTML characters including attributes, CSS selectors, 20 computed properties, element, region and stroke boxes, style changes and page title. The script neither draws nor handles comments, Attach or Send.
- **Validation.** Accept only the fixed shape during picking. Limit elements to 50, regions and strokes to 100 each and style changes to 200 across the allowed properties. Character limits are 255 for tags, 4,000 for HTML previews and styles, 2,048 for selectors and titles. Truncate longer titles. Require finite box numbers. Drop all other messages including page submissions. Use Liquid's own navigation address.
- **Confirmation.** Liquid docks the comment box at bottom right independently of page input. Each element shows its tag and up to 60 characters of text from its preview. Agents receive the reported HTML (normally 500 characters, up to 4,000 accepted). Only the person's Attach, Enter or Cmd/Ctrl+Enter creates or sends a chip, disabled until the current selection has been shown for 300 ms to prevent last-moment substitution.
- **Capture.** Attach and Send request a WebKit image while marks remain visible, with 20 points around targets clipped to the viewport. The image stays with the thread-bound chip. Upload it only on send as an attachment named after the annotation and reference it only when included. Remove the chip from the composer during send. Failure discards the image and returns the chip to the original thread.
- A fixed script in each loaded main frame sends ⌘=, ⌘+, ⌘-, ⌘0, ⌘F, ⌘R and ⌘L over `LiquidKeys` when the page has not handled the key first, and marks the key handled so macOS's menus do not act on it too.
- Open DevTools makes that page's WebKit view inspectable, so Safari's Web Inspector can read and change the page until its view closes. Clear cookies and Clear cache, and Hard reload, which clears the cache first, act on the shared store below.
- Recently used pages, their addresses and titles, are kept per agent host and project in `browser_history.json` in Liquid's settings folder, in plain text, at most 50 for each of 20 projects, with addresses of at most 2,048 and titles of at most 512 characters, as T3 Code keeps them (ADR-0355).
- Capture screenshot asks WebKit for a picture of the visible page only when clicked and writes it as a PNG to `browser-artifacts` in Liquid's settings folder (ADR-0355); Liquid deletes none of them. Appearance sets the page view's macOS appearance and reads nothing from the page.
- A localhost address on a remote thread's agent host opens through that thread's preview relay ([Meta-Harness agent sessions](#meta-harness-agent-sessions)): the host's named port on the same port of this computer, and no other host's loopback.
- A server browser tab (GLOSSARY) shows a tab of T3's server browser on the thread's agent host (ADR-0356). Meta-Harness lists, opens, closes, adjusts and resizes those tabs, and streams them, with its own T3 session, for the same callers that may open a preview relay; a linked host may not. Each connection to Meta-Harness holds at most 16 views; each holds at most 16 unread frames, and T3 sends a frame only after Meta-Harness acknowledges the one before. From T3, Meta-Harness passes on binary frames and only the 12 message types of T3's viewer, each at most 64 KiB; to T3 it sends only the 15 input types T3's viewer sends, each at most 64 KiB. T3 accepts page input only from the viewer that holds the tab's control, which the person takes with Take control, and refuses the agent's actions while a person holds it; Liquid sends keys, mouse, wheel and pasted text only then. Text the page copies is written to this computer's clipboard only while the person has control. Liquid opens no download, file chooser, popup or sign-in dialog of a server tab and sends no credentials to one.

Shared storage: the WebView uses the package's default WebKit data store of the Liquid app. Its cookies, local storage and caches persist across launches and are shared by every Browser tab of this Liquid install. Liquid's Flutter surfaces keep no web storage, and the replica, its key and the device tokens are kept outside WebKit's store.

Accepted risks: a page reaches this computer's loopback services as any browser page does, a server browser tab's page reaches what its agent host reaches and receives whatever the person types into it, passwords included, a relayed page reaches its host's named port the same way (ADR-0352), and a web page cannot send Meta-Harness's bearer token. An attached or sent annotation gives the agent the selected elements' HTML, selectors and computed styles, the page title and a picture of the marked area as context, so page text there is a prompt-injection surface that the person accepts by attaching. Pages run JavaScript, which WebKit's engine updates with macOS. Liquid adds no handler for popups, downloads, permission requests or certificate prompts, so the package's defaults decide them.

## Liquid HTML renders

An HTML render (GLOSSARY) is a page an agent wrote with T3 Code's `html_render` tool. Meta-Harness reads it from T3 Code's asset route as an inline `text/html` attachment of at most 25 MiB (`ThreadCall::HtmlRenderPage`), and Liquid shows it in its own WebKit view of `webview_flutter_wkwebview`. Implemented:

- The page loads as a string with no base address, so it runs in an opaque origin (`about:blank`, origin `null`): WebKit refuses its `localStorage` and IndexedDB with `SecurityError` and gives it no cookies, so it cannot reach the Browser tab's data or Liquid's own. Checked natively with `WKWebView.loadHTMLString(_:baseURL: nil)`, the call the plugin makes for a load without a base URL.
- Every navigation after the first load is refused, so links, forms and redirects go nowhere; Liquid handles no popup, download or permission request.
- The page's only channel to Liquid, `LiquidRenderSize`, carries a height; Liquid accepts a finite height up to 1,000,000 pixels and nothing else. Liquid sends the page its theme as T3 Code's `host-context-changed` message.

Accepted risks: the page runs JavaScript and may fetch from the network, as T3 Code's renders may; it sees no Liquid or T3 Code credential. An agent can show misleading content there, as it can in its reply.

## Supply chain

Minimize dependencies, pin exactly and commit locks. CI runs `cargo audit` (RustSec), `cargo deny` ([licenses, bans, sources and advisories](deny.toml)) and `pnpm audit`. Build scripts and procedural macros execute during compilation. Isolation must limit damage regardless of language.

TLS: rustls uses its aws-lc-rs provider, which compiles AWS-LC from the `aws-lc-sys` crate and offers hybrid X25519MLKEM768 post-quantum key exchange first by default. The `ring` provider is not used: rustls 0.23.48 deprecates it, and it has no post-quantum key exchange.

Liquid's terminal renderer, libghostty (ADR-0351), and its flterm package are pre-1.0 with a single upstream maintainer each. CI builds libghostty from Ghostty's pinned commit with Zig 0.16.0, checking the Zig archive's SHA-256 and the commit's SHA, and never uses the prebuilt library. Liquid's build compiles libghostty from source (`source: compile` in `liquid/app/pubspec.yaml`) with whatever `zig` is on PATH and the Ghostty source the libghostty hook finds: `GHOSTTY_SRC`, a `ghostty/` checkout at the workspace root, or a GitHub source archive. A local build checks neither a commit nor a checksum; only CI does.

Each dependency addition or pin change, including Dependabot before merge, requires a result in the PR. Verify the actual upstream behind registry links, release-line support, maintainers, releases, platform bug responses and advisories from RustSec, GHSA, OSV and upstream. Repeat for vendored C libraries.

[Dependabot](.github/dependabot.yml) groups weekly Cargo, pub, npm and GitHub Actions updates at least three days old. Audit monthly beyond automated checks.

- toolchains: both `rust-toolchain.toml` files, Flutter in `liquid/app/pubspec.yaml`, `.node-version` and pnpm;
- the tools and downloads in `.github/workflows/ci.yml`, including the flutter_rust_bridge codegen;
- the T3 Code pin in `meta-harness/t3.lock` and the Node it declares;
- C libraries vendored inside crates, such as SQLCipher and OpenSSL, and the material in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md);
- host packages: Bubblewrap and `sandbox-exec` ([PLATFORMS.md](PLATFORMS.md));
- libghostty, flterm and Zig: the pins and checksums above, the libghostty and flterm releases, and their advisories and maintainers (ADR-0351);
- advisories published only in an upstream repository, for parsers of untrusted input, crypto and native code;
- maintainers: the real upstream behind registry links, bus factor, releases, and answers to bugs on our platforms.
