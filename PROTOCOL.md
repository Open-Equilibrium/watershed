# Protocol

The protocol is the **integration seam** between the tools. Tools are protocol clients, not compiled-in modules. This file is the canonical contract; build tools against it, not against each other's internals. Designed control/RPC surfaces use local JSON-RPC over stdio, but the implemented runtime stream is bare JSONL events. The envelope is transport-agnostic and all cross-tool state is addressed by IDs.

Flow Agent is a **standalone host-local product**, and its event stream is a public runtime contract in its own right (CLI JSONL mode, the `flow acp` binding and local session log all carry these events — see [`docs/concept/V-Spec_FlowAgent.html`](docs/concept/V-Spec_FlowAgent.html)). A Meta-Harness on the same host consumes that contract; neither Meta-Harness nor Liquid is required to run Flow Agent.

## Participants

Term definitions are in [GLOSSARY.md](GLOSSARY.md); the bullets state each participant's protocol role.

- **Flow Agent** — accepts commands on its host; its event stream is public.
- **Meta-Harness** — consumes events from CLI agents on its host through adapters; issues control/config commands; emits metrics; exposes a local-or-remote CLI/API/service surface for Liquid and BYOA, one command set over a private local or authenticated remote connection (ADR-0185; [V-Spec](docs/concept/V-Spec_MetaHarness.html)). It never controls another host's processes.
- **Liquid** — reads and mutates a local replica, exchanges committed Workspace changes through the Sync Server, and may present projections from one or more Meta-Harness instances, each retaining its instance identity, freshness and authority. It exposes its own Workspace CLI/API (ADR-0341; [V-Spec](docs/concept/V-Spec_Liquid.html)). Flow Agent and Meta-Harness do not mutate Liquid storage internals.
- **Sync Server** — exchanges Workspace changes resumably; it neither runs Liquid Apps nor routes Meta-Harness commands.
- **Adapters** — translate external agents (Codex CLI, Claude Code and future agents) into the same contract.

## Topology and ownership invariants

- Agent-process ownership is host-local: a Meta-Harness may start, stop and observe only CLI processes on its own host.
- API reachability is independent of execution locality: Liquid or BYOA may call a Meta-Harness from another device when authenticated transport exists.
- Liquid routes every live command to the Meta-Harness instance that owns the addressed session or configuration. A merged projection never creates cross-instance authority.
- Replica, sync and headless-replica rules, including the replication unit and behavior without connectivity, are canonical in the [Liquid V-Spec](docs/concept/V-Spec_Liquid.html#sync).
- Workspace sync and live agent control are separate planes. Sync exchanges Liquid Actions/state; it does not tunnel Meta-Harness commands or imply that cached agent state is controllable offline.
- Agents use Liquid through the Workspace CLI/API and effective Roles. No visibility, View placement, Connection or Meta-Harness reachability grants implicit Workspace authority.

## MVP boundary

Protocol v0 is designed for the Flow Agent CLI MVP and later Meta-Harness integration. Protocol correctness must not depend on Watershed owning version control ([SECURITY.md](SECURITY.md#mvp-vcs-boundary)); host Git/project events may appear as artifacts when the host tool provides them.

## Runtime event families (v0 scope)

- **Session lifecycle:** `session.started | session.paused | session.resumed | session.completed | session.failed`.
- **Flow/activity:** `flow.started | flow.completed | flow.failed | phase.entered | phase.completed | phase.failed`.
- **Transcript:** `message.delta | message.completed` (near-real-time transcript sync; deltas are first-class).
- **Tool/runtime:** `tool.started | tool.progress | tool.completed | tool.failed | tool.timed_out`.
- **Artifacts:** `artifact.logged` (logs, summaries, handoff packs, checkpoints, host-provided diffs).
- **Attention:** `attention.requested` (input/approval required).
- **Metrics:** `metric.sample` (AgentPulse).
- **Errors:** `error` (generic runtime/protocol error event).

Runtime events use the v0 Flow Agent short-form names above. `message.delta` and `tool.progress` stay first-class for near-real-time consumers. Do not maintain a second event naming convention.

M1 Flow Agent emits the families exercised by the explicit fixture profile and runtime error paths. M1.1 also emits `tool.timed_out`; `session.paused`, `artifact.logged`, `attention.requested` and `metric.sample` remain v0-designed names for later emitters.

### v0 lifecycle ordering

- `session.started` is the first event. `session.completed` or `session.failed` is last and requires every started flow, Phase execution, Tool and message to be terminal.
- A flow-scoped event follows its unique `flow.started` and precedes that flow's `flow.completed` or `flow.failed`.
- `phase.entered` opens one uniquely identified Phase iteration. A composite Phase may open only its ordered child Phases; it makes no provider turn. A leaf Phase may open provider messages and provider-requested Tools. The matching `phase.completed` carries the typed result; `phase.failed` closes that Phase and its active ancestors on failure.
- Repeating a Phase creates a new `phase_execution_id` and increments its local `iteration`. Repetition stops when exact typed equality satisfies the declared `until` predicate; reaching `max_iterations` first fails the Phase. All nested iterations count toward the top-level Flow limit.
- `tool.started` belongs to the active leaf Phase. Its progress and terminal event use the same flow, Phase and Tool identity. The retained Executor must first return `Ready`; Flow Agent commits `tool.started` and only then sends `Start` to that same process. A preflight `Error` occurs without `tool.started`, `Start` or a Tool result; after `tool.started`, exactly one terminal Tool event follows.
- `message.delta` belongs to the active leaf Phase and starts a message identity; provider transcript content is UTF-8-split into ordered deltas that fit the canonical event limit, and further deltas plus the matching `message.completed` retain its role. Completed lifecycle identities cannot be reused. A [steering message](#acp-binding-flow-acp) is a `user` message; only an agent's `message.completed` carries a context manifest.

Command/request messages are not runtime event types; the control surface is the [ACP binding](#acp-binding-flow-acp). Resulting runtime events may use `correlation_id` to link back to a request, and must still address state by IDs.

## Required v0 event-envelope fields

The v0 wire format is one UTF-8 JSON object per event. JSONL mode and the session's ordered event segments store one event object per line. Protocol v0 has an exclusive JSON container-recursion limit of 128 across the complete event object: the envelope root counts, a path containing at most 127 arrays or objects is accepted, and entering the 128th is rejected before recursive processing. Constructed payloads, additive fields, ordinary and canonical event serialization, and the public canonical-JSON helper enforce the same boundary; for the helper, the supplied value is the root.

| Field | Type / rule |
| --- | --- |
| `protocol_version` | string, fixed to `"0"` for v0 |
| `event_id` | non-empty opaque string, unique within the session |
| `event_type` | one of the v0 runtime event names above |
| `session_id` | exactly the `run_session_id` of the linear run that emitted the event |
| `flow_id` | optional runtime flow invocation id when flow-scoped; unique within the session |
| `parent_flow_id` | optional parent runtime flow invocation id; Flow Agent's Runs leave it out, because a subflow runs as a Run of its own |
| `sequence` | unsigned integer, starts at 1 and increases by exactly 1 per `run_session_id` |
| `timestamp` | canonical RFC 3339 UTC form ending in literal `Z`; numeric zero offsets are not accepted |
| `source` | non-empty opaque string identifying the emitter, e.g. `flow-agent-cli` |
| `payload` | JSON object; event-specific fields below |
| `correlation_id` | optional non-empty opaque string linking request/result events |

Consumers retain unknown top-level fields so additive v0 extensions survive replay and forwarding unchanged.

M1 Flow Agent derives timestamps from its event clock: `timestamp = base + (sequence - 1) seconds`. Fixture workspaces use a fixed base for byte-stable golden streams; non-fixture workspaces use a wall-clock base captured once at session start rather than sampling wall time per event.

## v0 ID safety and flow identity

- `conversation_id` and `run_session_id` are opaque tokens, not paths. Both match `^[a-z0-9_-]{1,128}$` except Windows DOS device basenames (`con`, `prn`, `aux`, `nul`, `com1`–`com9`, `lpt1`–`lpt9`). Producers reject path separators (`/`, `\`), drive prefixes, absolute paths, percent-encoded separators, `.`, `..`, empty strings and all other non-matching values before filesystem access. Lowercase-only ids avoid filename aliases on case-insensitive targets. In M1.1 every runtime event `session_id` is byte-for-byte its run's `run_session_id`; the enclosing `conversation_id` is supplied by the addressed command or resolved from `history.jsonl`, never inferred from event bytes.
- `flow_id` is a runtime invocation id, not the registry/definition id.
- Flow definition identity travels in payload fields, not in `flow_id`. `flow.*` events carry `flow_definition_id`; `flow_name` is optional display metadata.

## M1.1 authoring CLI grammar

`core/core-script/schemas/registry-block.schema.json` documents the intended field/type shape; the `core-script` parser and model own executable acceptance as specified in [`SECURITY.md`](SECURITY.md#principle-scripts-define-enforcement-must-match-the-claim). Block names and references are compared in NFC form; any other non-NFC definition text, such as a script body, prompt, argument literal, allowed value or pattern, is refused, never converted ([ADR-0258](docs/adr/ADR-LOG.md)). The descriptor below is the complete CLI mapping. Outside a delimited group, flags may appear in any order. A singleton appears exactly once unless shown optional, a repeatable flag or group appends in occurrence order, and an absent repeat means an empty array. Unknown or non-UTF-8 arguments, duplicate singletons, incomplete groups and fields invalid for the selected kind fail before filesystem mutation.

```text
common              := --id ID --name NAME
flow init           := flow init [--registry-root PATH]
flow validate       := flow validate [FLOW_REF]
instruction         := flow create instruction common
                       (--prompt-file PATH | --prompt-stdin) instruction-parameter*
phase               := flow create phase common [--instruction-ref REF]* [--tool-ref REF]*
                       [--phase-ref REF]* --output-contract-file PATH
                       [--result-from REF] [phase-loop] transition* subflow*
flow                 := flow create flow common --phase-ref REF [--phase-ref REF]*
                       transition*
predefined tool     := flow create tool common --tool-kind predefined-command
                       --command-id COMMAND_ID [--argv TEXT]* parameter*
own-script tool     := flow create tool common --tool-kind own-script
                       (--script-body-file PATH | --script-body-stdin) parameter*

instruction-parameter
                    := --parameter --parameter-name NAME
                       --parameter-contract-file PATH --end-parameter
parameter           := --parameter --parameter-name PARAM_NAME
                       --parameter-value-type (none|string|integer|workspace-relative-path|enum)
                       --parameter-required (true|false)
                       [--parameter-allowed-value TEXT]*
                       [--parameter-value-pattern TEXT]
                       [--parameter-max-length U16]
                       [--parameter-min I64] [--parameter-max I64]
                       --end-parameter
subflow             := --subflow --subflow-ref REF
                       (--subflow-start-llm | --subflow-start-each FIELD)
                       [--subflow-continue-on-error] --end-subflow
phase-loop          := --loop --loop-max-iterations U8
                       --loop-until-file PATH --end-loop
transition          := --transition --transition-from-phase-ref REF
                       --transition-to-phase-ref REF
                       --transition-when-file PATH --end-transition
```

`flow init`, `flow validate` and `flow create` operate only on the Global Flow home.

The field mapping is literal: `--id`/`--name` map to every block's `id`/`name`; hyphenated singleton flags map to the same snake-case field; singular repeat flags map to arrays (`--argv` to `command.argv`, `--instruction-ref` to `instruction_refs`, `--tool-ref` to `tool_refs`, `--phase-ref` to `phase_refs`). Instruction parameter groups map to `parameters[]`; Tool parameter groups map to `allowed_parameters[]`; subflow groups map to `subflows[]` with `flow`, `start: llm` or `start: {each: FIELD}`, and `continue_on_error`. Loop and Transition files contain one bounded `ValuePredicate`; output and parameter files contain one closed `ValueContract`. For own-script Tools, the body maps to `script_body`; `command: script:<tool-id>` and `script_runtime: posix-sh` are derived.

Group fields occur only inside their matching begin/end markers and in the displayed order, except that a Tool parameter's optional constraint flags may appear in any order after its required `name`, `value_type` and `required` fields. Type `none` permits no constraint flags; `string` requires exactly one pattern and maximum length; `enum` requires at least one allowed value; `integer` permits only optional minimum/maximum; `workspace-relative-path` permits only optional pattern/maximum length. A pattern is a finite Rust `regex` that must match the whole value; it is refused when an inline flag group names the verbose flag `x`, such as `(?x)`, `(?ix:…)` or `(?i-x)`, and an escaped or bracketed look-alike is refused too, since the check fails closed. A Flow requires at least one direct Phase. A leaf Phase has no child `phase_refs`, omits `result_from` and child Transitions, and may declare Instructions and Tools. A composite Phase has child `phase_refs`, declares exactly one `result_from` child with the same output contract, and declares no Instructions, Tools or subflows. A loop permits 1–32 iterations. Each Transition names two direct sibling Phases, points strictly forward, and its predicate is valid against the source output contract.

Each Tool value placeholder consumes exactly one argv token. Text is preserved as exact UTF-8 after OS-shell argument decoding; Flow Agent performs no secondary splitting, unescaping, interpolation or locale conversion. Enums and Boolean values are the exact lowercase literals shown. `I64` uses `0` or `-?[1-9][0-9]*` within signed 64-bit range; unsigned values use canonical decimal without leading zeroes and remain within their schema bounds. Prompt and script-body sources are mutually exclusive, stdin may be consumed once, and input is rejected incrementally on byte 65,537 before UTF-8 decoding or filesystem mutation, without waiting for later EOF. A prompt file's name has no semantics: an explicitly selected file may be named `SYSTEM.md` or anything else. Separately, Flow Agent reads optional `AGENTS.md` instructions first from the global home and then from the harness-start Workspace, so the local file has later context precedence; they have [no technical authority](SECURITY.md#m12-tool-execution-trust-boundary). The resulting one-block YAML must round-trip through the parser and semantic validator before publication.

## M1.1 runtime values

Root Flow input, Phase input/results, Instruction parameter values, provider-requested Tool parameters and Tool outputs share one closed, explicitly tagged `flow-value-v0` union. Every value is exactly `{"type":tag,"value":payload}`. The tags are `boolean`, `integer`, `string`, `list`, `map` and `session-object`; v0 has no floating-point value, null value or implicit coercion. An integer payload is a canonical decimal JSON string in the signed 64-bit range: `0` is the only zero, a negative value has one leading `-`, and leading zeroes or `+` are rejected. A session object contains only a canonical `session-object:sha256:<64-lowercase-hex>` URI.

The payload grammar is recursive and closed: Boolean and string payloads use their matching JSON scalar; an integer uses the canonical decimal string above; list and map payloads contain `flow-value-v0` values; and a session-object payload is the canonical URI. Each tagged value counts as one node and one depth level; each direct list or map member increases depth by one. Wrapper fields, the list/map payload container and map keys add no separate flow-value node or depth level.

Depth is at most 16 including the root. One list or map has at most 1,024 members, one value has at most 4,096 nodes and 64 KiB of [canonical inline JSON](#canonical-protocol-json-serialization-v0), and one run-input document has at most 1,024 values and 1 MiB of canonical JSON. Map keys are non-empty NFC strings of at most 256 Unicode scalars, unique after normalization and canonically ordered.

The versioned run-input document is `{"schema":"flow-run-input-v0","value":value}` and enters through at most one `flow run ... --inputs <file|->` source. The raw input source is capped at 1 MiB and rejected while reading before JSON parsing; canonical JSON has the separate 1 MiB limit above. The parser rejects duplicate member names and enforces the exclusive container-recursion limit of 128; semantic value depth is enforced separately. The complete value enters the selected root Flow's first selected Phase. No M1.1 registry Connection, port or implicit parameter route exists.

A successful Phase returns exactly one value matching its declared `output` contract. The complete value becomes the input of the next selected sibling Phase; the last selected direct Phase result becomes the Flow result. A composite Phase makes no provider call: it runs its direct child sequence and returns the executed child named by `result_from`, whose output contract must exactly match the composite contract. Skipping that child through a Transition fails the composite.

A successful leaf-Phase provider/Tool loop follows this durable path:

```mermaid
sequenceDiagram
  participant R as Runtime
  participant S as Run store
  participant P as Provider
  participant Y as Policy
  participant T as Tool
  loop Provider turns until typed Phase result
    R->>S: commit provider intent
    R->>P: send complete context
    P-->>R: result or zero or more Tool calls
    R->>S: commit provider result
    loop Each requested Tool call
      R->>Y: validate capability and parameters
      Y-->>R: allow or reject
      opt Allowed
        R->>S: commit Tool intent
        R->>T: bounded execution
        T-->>R: Tool result
        R->>S: commit Tool result
      end
    end
  end
```

A leaf Phase runs the provider loop. Its Instructions are rendered from their declared `{{name}}` placeholders: when parameters exist, the Phase input must be a map containing each named value and every value must satisfy its Instruction contract. Its declared Tools are sent to the provider as available capabilities. A Tool reference never schedules execution; only an explicit provider Tool call does. The call supplies one complete parameter map keyed by exact allowed-parameter names. Parameter kinds accept only their matching scalar tag, a flag accepts only Boolean `true`, and invalid values fail before launch. Present parameters render after literal base arguments in canonical name order: flags emit their name alone; every other value emits separate name and value tokens, with integers rendered in canonical decimal. The predefined `agent-read` command alone renders its `--file` name as `--`, making the value a `/bin/cat` operand. No shell, locale or environment interpretation occurs. The provider may request zero or more available Tools before returning the typed Phase result. Flow Agent sets no separate limit on provider turns, Tool calls in one response or total Tool calls in one Run. Agentic Engineers decide whether a long Run is intended and constrain it through Flow structure and Building Blocks; every call still obeys the existing invocation, event, byte, storage and deadline limits. During Responses SSE decoding, [RS-13](flow-agent/benchmarks/M1_1_BUDGETS.md#responses-stream) bounds accepted non-sentinel canonical JSON before any event is retained; SSE framing, inserted line feeds and the terminal sentinel do not count. Because a Tool result is unknowable before execution, Flow Agent does not reserve a worst-case result against a later provider-input budget before Tool dispatch. It durably commits the actual result, then applies the complete retained provider-input limit [RS-12](flow-agent/benchmarks/M1_1_BUDGETS.md#responses-stream) before any later provider request; an over-limit result ends the Run without another provider or Tool dispatch.

After one sibling Phase succeeds, its owner's ordered Transitions whose `from_phase_ref` names that Phase are evaluated in declaration order. The first predicate whose path resolves and whose value is exactly equal in type and value selects its later sibling target; otherwise execution falls through to the next sibling. Predicates do not coerce, project or transform the handed-off result. A Transition cannot point backward or leave its owner's direct sibling list. Failure never takes a Transition.

An optional Phase loop repeats that whole Phase, including a composite's children, with the prior successful result as the next iteration input. `until` uses the same exact typed predicate; a match completes the Phase, while a miss repeats until the declared 1–32 maximum. Reaching the maximum without a match fails. One top-level Flow permits at most 512 Phase iterations across all nesting and loops; each [subflow instance](#subflow-instances) is its own Run.

M1.1 has no value projection/mapping language, backward edge, general retry/fallback policy, automatic Instruction-to-Tool import, dynamic structural proposal or addressable artifact routing.

`flow-tool-result-v0` is one outer `flow-value-v0` map. Its exact canonical zero-exit, empty-stream bytes are `{"type":"map","value":{"exit_code":{"type":"integer","value":"0"},"schema":{"type":"string","value":"flow-tool-result-v0"},"status":{"type":"string","value":"completed"},"stderr":{"type":"string","value":""},"stdout":{"type":"string","value":""}}}`. `schema`, `status` and `exit_code` are therefore tagged values, not raw JSON scalars; `status` is `completed`, `failed`, `timed-out` or `cancelled`. The map has exactly `schema`, `status`, `stdout` and `stderr`, plus `exit_code` only when a numeric normal exit was observed before the final classification; omission is the sole no-exit representation. The outer map and each child count under the ordinary node/depth rules: the complete value has five nodes without `exit_code`, six with it, and depth two. Stdout and stderr are string or session-object flow values: binary bytes or valid UTF-8 that cannot fit inline become one verified session object per stream. Valid UTF-8 streams remain strings only when the complete tagged Tool-result value fits the ordinary value limit; otherwise every non-empty inline stream becomes an object and an empty stream remains an empty string. The complete value is validated against all ordinary value limits before publication. The [TR-01/TR-02](flow-agent/benchmarks/M1_1_BUDGETS.md#tool-runner) per-stream collector caps remain below the existing immutable-object limit; their boundary evidence must pass before productive behavior is enabled.

Preflight and policy rejection occurs before `tool.started`, creates no Tool result and retains the existing preflight-failure lifecycle. Companion launch, request parsing and preparation may precede that event; native restriction setup and Tool launch require matching `Start`. A validated productive Executor response produces exactly one terminal Tool event and synchronized terminal Run Log record. If a process of the Tool's group outlives cleanup after a completed Executor response, that record keeps the answer's status, output and exit code and uses `flow-tool-attempt-output-v2` with `process_cleanup_unknown: true`; the Run then stops with reason `process_cleanup_unknown`. Any other response, or cleanup whose leader cannot be observed, fails stop. Dispatched intent without validated terminal evidence remains `uncertain` ([ADR-0261](docs/adr/ADR-LOG.md)). The three evidence-only rows below belong solely to the gated direct-process M1.1 evidence runner; the productive Executor cannot emit them.

| Final condition | Terminal event | Result status | Classification / `error` | `exit_code` |
|---|---|---|---|---|
| normal exit 0 | `tool.completed` | `completed` | omitted | `0` |
| normal nonzero exit | `tool.failed` | `failed` | `nonzero_exit` | observed signed code |
| signal termination | `tool.failed` | `failed` | `signal_termination` | omitted |
| setup failure (evidence-only) | `tool.failed` | `failed` | `process_setup_failed` | omitted |
| cancellation | `tool.failed` | `cancelled` | `cancelled` | omitted |
| policy runtime deadline | `tool.timed_out` | `timed-out` | `tool_timed_out` | omitted |
| stdout, stderr or simultaneous cap breach | `tool.failed` | `failed` | `stdout_cap_exceeded`, `stderr_cap_exceeded` or `stdout_stderr_cap_exceeded` | prior observed normal code only |
| group signaling failure (evidence-only) | `tool.failed` | `failed` | `process_signal_failed` | prior observed normal code only |
| reap failure (evidence-only) | `tool.failed` | `failed` | `process_reap_failed` | prior observed normal code only |
| collector read or join failure | `tool.failed` | `failed` | `output_collector_failed` | prior observed normal code only |
| drain deadline without EOF | `tool.failed` | `failed` | `output_drain_timeout` | prior observed normal code only |

One serialized terminal arbiter chooses the primary trigger. At one arbitration point, an output cap takes precedence over cancellation, cancellation over the runtime deadline, and the deadline over a process exit; otherwise the first observed trigger wins. Cleanup-induced exits never add `exit_code`. After any primary trigger, live-group signaling and reap use the separate TERM-grace and forced-reap deadlines in the [Tool-runner budget matrix](flow-agent/benchmarks/M1_1_BUDGETS.md#tool-runner); only after bounded supervision completes or fails does the fixed monotonic output-drain deadline begin. Tool-root status and group signaling do not attest that arbitrary hostile descendants have ended. An output cap reached while output drains after a process exit replaces that exit, a later collector failure replaces the primary classification, and missing EOF at the drain deadline replaces every earlier classification with `output_drain_timeout`; collectors then force-close and retain only each bounded prefix. Any result other than `completed` is synchronized, emits its listed Tool event, then closes the active Phase and its ancestors with `phase.failed`, emits innermost-to-root `flow.failed` events and final `session.failed`; no Transition, loop iteration or later Phase runs. Workspace side effects are never inferred as values, and branching or Resume never rolls them back.

## M1.1 Codex subscription provider

M1.1 owns the versioned Codex wire contract in this section. Changes require review and matching protocol fixtures. This login relies on an unpublished endpoint, not a documented API ([ADR-0263](docs/adr/ADR-LOG.md)); the documented alternative is the [OpenAI-compatible endpoint provider](#m11-openai-compatible-endpoint-provider).

The exact operator commands are `flow auth login openai-codex <--browser|--device>`, `flow auth status openai-codex` and `flow auth logout openai-codex`. Flow Agent stores credentials at `$HOME/Library/Application Support/flow-agent/credentials.json` on macOS and `${XDG_CONFIG_HOME:-$HOME/.config}/flow-agent/credentials.json` on Linux; the resolved configuration base must be absolute.

The public OAuth client id is `app_EMoamEEZ73f0CkXaXp7hrann`. Browser login opens `https://auth.openai.com/oauth/authorize` with `response_type=code`, that client id, redirect URI `http://localhost:1455/auth/callback`, scope `openid profile email offline_access`, a fresh state, PKCE `code_challenge` with `code_challenge_method=S256`, `id_token_add_organizations=true`, `codex_cli_simplified_flow=true` and `originator=flow-agent`. Its listener binds only `127.0.0.1:1455`; it does not resolve `localhost`, listen on IPv6 or accept a callback-host override. The complete callback HTTP head is bounded by [OA-01](flow-agent/benchmarks/M1_1_BUDGETS.md#oauth-and-authentication). The callback accepts only `/auth/callback`, requires byte-exact equality with the generated state and exactly one authorization code; a state-matching callback with exactly one nonempty `error` and no code ends login with the stable redacted authentication failure. State, code and error have no separate byte limits inside that bounded head. The presented instruction tells the operator to cancel and use the independent `--device` command if the browser callback does not complete, including when the browser selects IPv6 for `localhost`; M1.1 accepts no manually pasted browser code or redirect URL. Code exchange posts form fields `grant_type=authorization_code`, `client_id`, `code`, `code_verifier` and the same redirect URI to `https://auth.openai.com/oauth/token`.

Device login posts JSON `{client_id}` to `https://auth.openai.com/api/accounts/deviceauth/usercode`, presents `https://auth.openai.com/codex/device`, and polls `https://auth.openai.com/api/accounts/deviceauth/token` with JSON `{device_auth_id,user_code}` at the server interval. The interval is a positive whole number of seconds encoded as a JSON integer or trimmed decimal string and must satisfy [OA-16](flow-agent/benchmarks/M1_1_BUDGETS.md#oauth-and-authentication). Authorization-pending responses, including an HTTP 403 or 404 poll status, continue; `slow_down` adds its protocol-specified increment with checked arithmetic and rejects a value beyond OA-16. Every wait is capped by the remaining complete-poll deadline in [OA-23](flow-agent/benchmarks/M1_1_BUDGETS.md#oauth-and-authentication). Its returned authorization code and verifier use the same token exchange with redirect URI `https://auth.openai.com/deviceauth/callback`. Both exchanges require `access_token`, `id_token`, `refresh_token` and `expires_in`, where `expires_in` is a positive JSON integer number of seconds satisfying [OA-17](flow-agent/benchmarks/M1_1_BUDGETS.md#oauth-and-authentication). Flow Agent computes `expires` with checked `current_epoch_milliseconds + expires_in * 1000` arithmetic and obtains `accountId` plus regulated-account routing from ID-token claim `['https://api.openai.com/auth']`. A missing, malformed, out-of-range or overflowing token, routing claim, interval or expiry value fails with the stable redacted authentication/protocol classification and leaves the prior credential record unchanged.

Flow Agent stores only its own entries, the `openai-codex` one as `{type:"oauth",access,refresh,expires,accountId,isFedramp}` and never reads or imports another client's cache. A safely protected record that does not decode, including one without explicit routing metadata, fails closed as authentication required; login replaces it and logout removes it, and `flow auth status` reports the same condition with the exit status of `not authenticated`. The cache parent is mode `0700` and the file is mode `0600`; inability to establish this protection fails closed. An operating-system-managed bounded exclusive store lock protects every mutation and is released when its holder ends, so a persistent lock-file name cannot block later authentication. When at most five minutes remain, resolution acquires that lock, re-reads the record, refreshes only if it is still near expiry, and posts form fields `grant_type=refresh_token`, `refresh_token` and `client_id` to the token endpoint. Refresh requires a replacement access token and retains any ID-derived routing or refresh value omitted by the provider; returned values replace their prior value, returned ID routing must preserve the account id, and an access token without `expires_in` supplies its bounded JWT `exp`. A valid response writes and synchronizes a complete staged `openai-codex` record under the lock; failure before rename leaves the prior record and fails authentication. Rename is the atomic publication commit. A later target-protection or parent-directory synchronization failure returns the distinct redacted published-but-not-finalized credential result: the complete replacement remains published, authentication fails without another provider request, and the lock and staging name are released. The next locked credential operation re-reads and validates that complete record, retries its protection and directory finalization, then deterministically uses the replacement without repeating refresh when it is no longer near expiry. Logout removes only that local record under the lock. Flow Agent makes no server revocation request, so M1.1 makes no revocation claim.

Flow Agent sends direct streaming requests to `https://chatgpt.com/backend-api/codex/responses` with the bearer token and ID-token-derived ChatGPT account routing while retaining orchestration, Tool execution, context and persistence ownership. A regulated account carries `X-OpenAI-Fedramp: true`; routing without an explicit persisted classification fails before provider contact. Requests are provider-stateless: each carries the complete deterministic context and declared function Tools; opaque ordered provider output required for continuation is persisted before Tool launch and replayed byte-identically with function results. Durable output uses the closed `flow-provider-output-v2` reference schema and one or more verified immutable objects. Each `response.output_item.done` event carries exactly one output item. Missing authentication fails before contact. A definitive HTTP rejection or terminal provider error ends the attempt as `provider_error`, persists and displays an optional HTTP status plus the provider's direct message truncated to the [RS-14](flow-agent/benchmarks/M1_1_BUDGETS.md#responses-stream) bound, and is never retried. Flow Agent does not sanitize or reinterpret that provider text. A failure before a response is definitive, or an incomplete/indeterminate stream, leaves the attempt `uncertain`; it is also never retried automatically. A reply that ends but breaks the Responses format (a repeated call id, a `message` output item without `content`, data after its terminal event, or a reply that is not `text/event-stream`) ends the attempt as `provider_reply_invalid`, with a message labelled as Flow Agent's own; it is neither `provider_error` nor `uncertain` and is never retried ([ADR-0260](docs/adr/ADR-LOG.md)). Credential exclusion follows [SECURITY.md](SECURITY.md#provider-authentication). The M1.1 budgets select the interval and expiry maxima, reachable authentication/response parser caps, the credential-store lock deadline, authentication/Responses connect, response-header, idle/inter-event and overall deadlines, the retained provider-input aggregate cap and the decoded SSE-stream cap. One internal asynchronous Rustls-backed transport keeps these deadlines independently enforceable behind synchronous Flow Agent commands; the exact gates are in `flow-agent/benchmarks/M1_1_BUDGETS.md`.

Every provider request includes an opaque `prompt_cache_key`: 64 lowercase hexadecimal SHA-256 characters derived from length-prefixed `flow-prompt-cache-key-v0`, provider identity `openai-codex`, `conversation_id` and configured model. Raw identifiers and prompt content never appear in the key; changing the Conversation or model changes the key. Flow Agent sends no private cache-affinity header, cache retention option or explicit cache breakpoint. Each completed provider attempt durably retains whichever optional unsigned 64-bit counters the endpoint reports: uncached `input_tokens`, `output_tokens`, `cache_read_tokens` and `cache_write_tokens`. Uncached input equals reported total input minus cache-read and cache-write tokens; an overflow, non-integer, negative value or cached subtotal above total input is a protocol failure. Missing counters remain absent. Flow Agent claims observed reuse only when the endpoint reports cache-read tokens and assigns neither currency cost nor subscription-quota value to these counters.

Before durable intent, the concrete Run writer inventories its current event, context, metadata and object usage and admits the complete applicable [PR-01/PR-02](flow-agent/benchmarks/M1_1_BUDGETS.md#productive-dispatch-reservation) envelope. Admission uses checked arithmetic against every stream, metadata, object, bundle and lifecycle-closure limit; rejection persists no intent and starts no provider request or Tool process. The complete finite evidence table is canonical in `flow-agent/benchmarks/M1_1_BUDGETS.md`.

Before every explicit provider attempt or provider-requested Tool call, Flow Agent synchronizes a durable attempt intent. A Tool intent also binds the expected applied-policy digest of the complete resolved invocation and protected inventory. An Executor failure during preflight, a definitive rejection included, closes that intent and replays without `tool.started`, another preflight, `Start` or Tool redispatch. Cancellation during preflight closes the Tool attempt with exact `{"schema":"flow-attempt-cancelled-v1","stage":"preflight"}` durable output; cancellation after committed `tool.started`, including before `Start`, uses stage `started`. Recovery replays `tool.started` only for `started`, and v0 records (`flow-attempt-cancelled-v0`) read as `started`. Resume can reconstruct a missing recovery record from that Run Log result without redispatch. Provider cancellation keeps `flow-attempt-cancelled-v0`. After Flow Agent may have sent `Start`, missing or invalid terminal evidence leaves the intent `uncertain`; Resume never relaunches it automatically. Failure to commit `tool.started` closes the waiting Executor without `Start`, native restriction setup or Tool creation, while the already durable intent follows the same conservative uncertainty rule. `flow reconcile-tool <conversation-id> <run-session-id> --result <file|->` accepts one exact canonical `flow-tool-attempt-output-v1` evidence document containing exactly `schema`, `request_hash`, `enforcement` and `tool_result`. It validates the request hash and enforcement receipt against the uncertain intent, validates the `flow-tool-result-v0` value and referenced-object bounds, derives the only uncertain Tool attempt in that Run and appends its terminal result once. The command exposes no attempt id. Zero or multiple eligible attempts reject without Run mutation; provider attempts are not eligible. This provides at-most-once Flow Agent dispatch after intent, not exactly-once external effect.

Flow Agent retains system DNS and its existing transport dependencies with one process-owned network runtime. Authentication and Responses share the lookup capacity in [OA-24](flow-agent/benchmarks/M1_1_BUDGETS.md#oauth-and-authentication). Admission waits only within the existing request deadline; admitted queued or executing lookups retain their slots until the actual system lookup finishes, even after request cancellation. Runtime shutdown never waits for stalled lookups. Exhausted slots prevent new lookups until existing work completes or the process exits; request timeout and cancellation still return without waiting for that work.

## M1.1 OpenAI-compatible endpoint provider

The provider id is `openai-compatible` ([ADR-0263](docs/adr/ADR-LOG.md)). Global configuration selects it with `provider: openai-compatible` and holds the model, `model_context_limit` and `output_reserve`, as for the subscription provider; it never holds a base URL. The base URL and the API key are kept together in the protected credential record: slot `openai-compatible` of the same owner-only `credentials.json` holds `{"type":"api-key","baseUrl":"<base URL>","key":"<key>"}`. Each write replaces the whole document atomically under the store lock. Every entry the write does not change stays byte for byte as stored, including a slot that does not decode and any unknown slot, so a write for one provider cannot destroy the other's record. An undecodable slot still fails closed as authentication required for its own provider, and its own login replaces it. A document that is not a JSON object with unique keys is replaced as a whole. A key therefore only ever goes to the host it was stored for.

The operator commands are `flow auth login openai-compatible --base-url <URL> --api-key`, `flow auth status openai-compatible` and `flow auth logout openai-compatible`. Login reads the key from standard input to its end, without its final newline; it refuses an interactive terminal, refuses a key given as an argument, and never reads the key from the environment. Status prints whether a key is stored and the base URL it is bound to, never the key. Logout removes only that slot.

The base URL must be `https`, or `http` with an IP-literal loopback host (for example `127.0.0.1` or `[::1]`), and carries no user information, query or fragment; names such as `localhost` are refused. The key must be a nonempty visible ASCII value. Requests go to `<base URL>/responses` with `Authorization: Bearer <key>`, `Accept: text/event-stream` and the Flow Agent user agent, and no subscription headers. Redirects are not followed, so the key never leaves the stored host. The request body, the context and Tool handling, and the outcomes are those of the subscription provider, except for the stream end: the reply ends at its first terminal event (`response.completed`, `response.failed`, `response.incomplete` or `error`). Flow Agent stops reading there without waiting for the connection to close, ignores any later data, and requires no `data: [DONE]`; the subscription endpoint still requires the sentinel. `response.failed`, `response.incomplete` and `error` events end the attempt as `provider_error`, and a stream that ends before a terminal event is `uncertain`.

No endpoint is listed as supported yet. An endpoint is listed only after the provider tests pass against it.

## M1.2 Executor protocol

The M1.2 Executor applies to productive Tool execution. Provider transport remains inside Flow Agent. Flow Agent owns invocation validation, canonical policy compilation, Executor selection and lifecycle, durable attempt ordering, result validation and public errors. An Executor owns one request's Flow-owned write protection setup, Tool launch, bounded I/O, root-process/process-group supervision and enforcement receipt. The native backend supplies protected-write denial inherited by Tool children; it does not interpret Building Blocks or guarantee absolute hostile-descendant cleanup. The Agentic Engineer owns trust in the complete Tool/helper/library/service chain.

The standard installation includes an administrator-owned `flow-executor` sibling of the resolved Flow Agent executable. The package-manager-independent `--no-default-executor` option is the only standard-install opt-out; it does not disable the fixture executor. Executor selection is administrator configuration outside the Global Flow registry: Building Blocks and provider output cannot name, replace or configure an Executor. `flow executor check` reports the effective selection and readiness; `flow executor configure --path <absolute-path>` atomically selects a Custom Executor in a current-user-protected `executor.json` beside the platform-standard Flow Agent credential store, and `flow executor configure --default` removes that override and restores sibling selection. There is no Workspace or environment override. A Custom Executor is an administrator-supplied implementation. Flow Agent documents and validates the protocol but does not certify or guarantee a third party's compatibility, policy equivalence, security, availability or upgrades.

Each Executor configuration-store instance retains its first successfully opened parent directory. Reads, locks, staged publication, recovery and reset remain relative to that retained object; replacing its pathname does not redirect later operations. Reading an absent parent creates no configuration state. Installed-program validation likewise walks every directory component without following links and opens the image relative to the checked parent. These retained identities participate in admission; they do not replace native write enforcement or its required native evidence.

### Process and framing contract

- Flow Agent derives the default Executor only from its own resolved executable directory or uses the protected absolute Custom Executor override. It opens the selected executable without workspace search, `PATH` lookup, shell parsing or environment interpolation. Selection and Custom configuration also validate Flow itself and any present official sibling; only a genuinely absent optional sibling is omitted. Productive execution fails with `executor_unavailable` when a required installed object is absent or unsafe, or the selected object is replaced, incompatible or not ready; there is no fallback or provider/user-selected escalation. Admission alone is not native enforcement.
- Before every probe or preflight spawn on both Linux and macOS, reopen the selected path through the existing no-follow installed-program admission walk and compare its device/inode identity with the retained image. Missing, unsafe or mismatched paths reject before spawn. Linux starts the retained image through `/proc/self/fd`; Mac starts the checked native installation path. These mechanics share the [ADR-0176 installation-trust boundary](SECURITY.md#flow-owned-write-protection-and-its-limits).
- Controller preparation retains the selected Flow home, platform store, required program images and any present official sibling, with their anchored parent directories. Before probing the Executor, one combined metadata inventory counts distinct covered hardlink names across directory roots and selected program names, counting an overlapping root once; it never reads credential/file contents or scans unrelated installed programs. Outside aliases, unsupported objects, replaced program names or incomplete inventory reject admission. Diagnostic/configuration checks inspect existing stores without creating an absent home; productive preparation first creates its required protected directories. The retained store roots own exclusive admission leases; Flow publishers take shared leases only around namespace mutations. Content append and whole Runs do not hold that lease. Publishers create, append, link and rename only inside protected directories, so staged and final names stay covered without per-file policy refresh; a failed cleanup leaves a protected stage, never a writable copy. The scan occurs once per prepared controller, not per Tool; directory traversal is incremental, with identity bookkeeping for visited directories and multiply linked files. The integrated native backends must preserve that admitted inventory against Tool/child writes. Cooperative leases alone do not constrain unconfined code.
- Flow Agent starts one fresh companion process for one operation. It writes exactly one `flow-executor-request-v0` document, reads one flushed `flow-executor-preflight-v0`, and retains that same process. `Ready` permits Flow Agent to commit `tool.started` but grants no execution authority. Flow Agent then writes exactly one matching `flow-executor-start-v0`, closes stdin and reads one terminal `flow-executor-result-v0`. A preflight `Error` is terminal without `Start` or a result. `<executor> --probe` returns one `flow-executor-probe-v0` document. The companion has no daemon, listening socket, persistent per-Flow boundary, pooled guest or remote transport.
- The process environment starts empty. Flow Agent keeps stdin open through `Ready`, then closes it after `Start`; it drains stdout and stderr concurrently under the Tool-runner byte and time bounds and treats stderr as bounded redacted diagnostics rather than protocol data. EOF, cancellation, malformed or oversized input, or a mismatched `Start` before execution authority aborts without native restriction setup or Tool creation.
- Preflight, `Start` publication and terminal handling each receive a fresh independent window of `timeout_ms` plus the five-second Executor allowance. The preflight window begins immediately before companion spawn. The `Start` window begins only after `Ready` and the successful durable `tool.started` commit, when Flow Agent begins publishing `Start`. The terminal window begins only after Flow Agent has written the complete matching `Start` and closed stdin, so no earlier stage consumes a later stage's time.
- All request, preflight, Start, result and probe schemas are closed, reject duplicate members, unknown versions, excess nesting and non-canonical integers, and use the ordinary protocol JSON parser limits. Each stage permits exactly its required canonical document and LF. Premature exit, a missing or unexpected stage, extra documents or trailing non-whitespace, malformed/oversized output, or any request-id mismatch is `executor_invalid_response`.

`flow-executor-request-v0` contains exactly `schema`, opaque per-attempt `request_id`, `policy_digest` and `resolved_policy`. The resolved policy is:

| Field | Meaning |
|---|---|
| `executable`, `argv` | Prevalidated absolute executable and literal argument vector; an argument-free invocation uses `[]`. |
| `environment` | Exact admitted name/value map; no ambient inheritance or Flow-owned provider credentials. |
| `working_directory` | Canonical absolute host directory. |
| `tool_id`, `tool_kind` | Validated Tool identity and kind. |
| `limits` | Exactly `{timeout_ms, max_stdout_bytes, max_stderr_bytes}`, all positive and subject to protocol bounds. |
| `protected_objects` | 1–128 records, each exactly `{descriptor, path, identity}`; `identity` is `{device, inode, kind}`, where `kind` is `file` or `directory`. |

Protected-object paths are unique canonical absolute host paths. The executable, working directory and protected-object paths, every literal argument and every environment name and value must already be Unicode NFC; Flow refuses any other value with `executor_policy_unsupported` before spawning the Executor and never converts it ([ADR-0258](docs/adr/ADR-LOG.md)). Records use sequential inherited descriptor slots starting at 32: record `i` uses `32 + i`, so the full range is FD 32–159. These descriptors carry already-open objects; the Executor verifies descriptor and path identity during preparation and again before execution. Flow chooses the [complete protected inventory](SECURITY.md#flow-owned-write-protection-and-its-limits). Unintended descriptors, writable protected handles and terminal authority must not reach the Tool.

`policy_digest` is lowercase SHA-256 over the canonical JSON serialization of the complete `resolved_policy` plus its final LF. It binds the executable, argv, environment, working directory, Tool identity, limits and protected objects. The request carries no second policy-byte field. It represents one invocation and carries no transcript or authority supplied by model output.

`flow-executor-preflight-v0` returns schema, matching `request_id` and an `outcome` of `ready` or `error`; errors also carry their stable code and bounded message. `flow-executor-start-v0` contains exactly schema and matching `request_id`; any other or absent control record denies execution. `Ready` and `Start` denote these protocol stages, with no compatibility fallback.

After `Start`, `flow-executor-result-v0` carries schema, matching `request_id` and either `outcome: "completed"` with `tool_result` and `enforcement`, or `outcome: "error"` with `flow_owned_write_protection_setup_failed` before a proven Tool launch. A completed envelope means terminal evidence is present, not necessarily Tool success. Its binary-safe `tool_result` has status, classification, optional numeric exit evidence and canonical padded-base64 stdout/stderr; Flow validates it and converts it to the public `flow-tool-result-v0` value above.

The enforcement receipt contains exactly `executor`, `executor_version`, `backend`, `backend_version`, `platform`, `applied_policy_digest` and `flow_owned_write_protection_active`. Flow requires a matching digest, the selected Executor/backend/platform identity and `flow_owned_write_protection_active: true` on every terminal execution response. It persists the validated canonical receipt with the terminal attempt before publishing success. Missing, mismatched or inactive evidence fails closed; after dispatch it leaves an uncertain effect. The receipt attests the requested write protection, not general isolation, descendant cleanup or truthful Tool results. A Custom Executor can lie; structural validation is not certification.

`flow-executor-probe-v0` reports schema, protocol versions, Executor/backend identity and versions, exact platform, supported policy features and Boolean `ready` from a no-Tool-spawn readiness check. The current required feature is `flow-owned-write-protection`; there are no runtime-mount manifests or per-Tool profiles. Flow probes once per prepared controller before durable productive Run reservation; failure creates no Run. `flow executor check` uses the same diagnostic probe. A passing probe is advisory; each invocation still validates identities and its receipt, and native tests must establish the actual boundary.

Stable integration failures are grouped without exposing request content:

| Boundary | Stable error | Meaning |
|---|---|---|
| Installation/configuration | `executor_unavailable` | No configured executable, unsafe path, missing prerequisite or failed readiness check. |
| Version/framing | `executor_protocol_mismatch` | No mutually supported protocol version. |
| Protocol validation | `executor_invalid_response` | Malformed, oversized, mismatched, unexpected or incomplete stage/evidence. |
| Policy validation | `executor_policy_unsupported` | Executor cannot apply the requested invocation/protected-object contract during preflight. |
| Flow-owned write protection preparation | `flow_owned_write_protection_setup_failed` | Backend failed after `Start` but before a proven Tool launch. |
| Tool lifecycle | Tool classifications | Flow-owned write protection was active; the Tool root exited, timed out, was cancelled or failed bounded output handling. This is not complete descendant-cleanup evidence. |

### Native backend contract

The integrated official backends target `ubuntu-24.04-x86_64` (`bubblewrap-seccomp`) and `macos-27-aarch64` (`seatbelt`). These identifiers describe implemented selection; [TESTING.md](TESTING.md#native-verification-status) owns native evidence and remaining acceptance gates.

Linux uses stock Bubblewrap with a host-root bind. Ancestor bind points prevent relocation without making unrelated siblings read-only; protected descriptor sources are overlaid read-only after those binds. A read-only `/proc`, private `/dev`, user/PID namespaces and seccomp support the narrow protection and descriptor/terminal boundary. A retained self-image descriptor starts the trusted inner Executor. Tool networking remains available; there is no network namespace denial, runtime-read profile, transient systemd scope, cgroup requirement or process/thread ceiling.

Mac invokes Apple's `/usr/bin/sandbox-exec` with a narrow Seatbelt policy: allow ordinary host access, deny writes to protected files/directories, deny ancestor unlink/move and direct terminal-device access, including later-created terminals, `/dev/tty` and console paths. Its inner Executor also starts from the checked native installation path under [ADR-0176](SECURITY.md#flow-owned-write-protection-and-its-limits); detected identity changes reject before that start without fallback. Paths are bound as parameters rather than interpolated profile source. The accepted deprecated-interface/OS-update risk requires native revalidation.

Both backends launch enforcement code with a sanitized environment, apply admitted Tool environment values only inside the established boundary, and remove inherited authority before Tool execution. Missing mechanisms, unsupported paths or failed identity/protection setup reject without fallback. Restriction inheritance must persist in surviving children, including new sessions and after parent exit. Supervision bounds output, Tool-root waiting, termination and cancellation; it neither rolls back effects nor proves absolute cleanup of arbitrary hostile descendants.

A private local control channel signals cancellation by closing its sending direction and returns the observed Tool-root status in the other direction; an inner failure before Tool launch returns an explicit not-launched record instead, reported as `flow_owned_write_protection_setup_failed`. It is not inherited by Tools. The outer Executor gives the trusted inner supervisor bounded cleanup time before force-stopping its launcher; killing the Bubblewrap monitor first would destroy the root-status evidence. A missing or malformed status remains uncertain, never an invented successful cleanup.

## Local run storage and M1.1 conversation trees

Flow Agent stores its global configuration, registry and runtime state outside the Workspace in one private user-global home. `FLOW_AGENT_HOME` may select an absolute home; otherwise it is `$HOME/.flow`. `config.yaml` is the sole implicit Flow configuration file; its registry root is resolved only beneath this home. Workspace configuration and registries are never read ([SECURITY.md](SECURITY.md#m12-tool-execution-trust-boundary)). `workspaces/workspace-v1-<sha256>/` contains runtime state for each canonical Workspace path, where the digest uses a versioned domain plus the length-prefixed canonical native path bytes. Distinct canonical paths remain distinct runtime stores, including bind-mount aliases that remain distinct after canonicalization; they do not select different Flow configuration authorities.

Explicit deterministic Fixture runs use a flat bundle within that Workspace store: event segments begin at `sessions/<session_id>.jsonl`, context-manifest segments begin at `logs/<session_id>.contexts.jsonl`, definition metadata is `logs/<session_id>.log`, immutable objects are `sessions/<session_id>.object.sha256-<64-lowercase-hex>`, and later segmented JSONL members insert a six-digit ordinal beginning with `000002` before `.jsonl`. Definition metadata records the selected `flow_definition_id`, `registry_hash` and `flow_definition_hash`; a Run started with a root input also records `root_input=present`, and Fixture Resume refuses that Run because the bundle does not store the input. The append, rotation, sequence, object, replay and safety-envelope semantics below remain the linear authority for one Fixture run. Each context-manifest persist checks only the stream length and final record, so a same-length edit of an earlier manifest record is detected when the Run finishes or the next writer opens the stream, not on the next persist.

Each productive Conversation uses one versioned directory:

```text
sessions/<conversation_id>/status.json
sessions/<conversation_id>/history.jsonl
sessions/<conversation_id>/runs/<run_session_id>/events.jsonl
sessions/<conversation_id>/runs/<run_session_id>/events.000002.jsonl
sessions/<conversation_id>/runs/<run_session_id>/contexts.jsonl
sessions/<conversation_id>/runs/<run_session_id>/contexts.000002.jsonl
sessions/<conversation_id>/runs/<run_session_id>/run-log.jsonl
sessions/<conversation_id>/runs/<run_session_id>/recovery.jsonl
sessions/<conversation_id>/runs/<run_session_id>/objects/<64-lowercase-hex>
sessions/<conversation_id>/runs/<run_session_id>/session.lock
```

A new Run synchronizes its definition record before productive provider or Tool effects.
`flow run <flow> [--inputs <file|->] [--emit jsonl]` starts a new conversation and its first Run. `flow resume <conversation-id> [--inputs <file|->] [--emit jsonl]` continues the newest committed entry in a new Run; adding `--from-entry <entry-id>` selects an older committed entry and creates a new branch. `--inputs -` reads one typed input document from stdin. Every continuation allocates the first free Run id derived from the conversation id, uses the selected entry as the new checkpoint's parent, retains all existing descendants and validates the selected Flow plus its resolved registry closure against the recorded definition hashes before provider or Tool dispatch.

`flow sessions status [--emit jsonl [--continuation-token <token>]]` is the bounded Conversation-listing command; `--continuation-token` is valid only with JSONL status output. Selecting one page may visit at most one [CV-03](flow-agent/benchmarks/M1_1_BUDGETS.md#conversations-and-run-logs) quantum of session-directory entries; entries past that quantum fail closed before summary work. Selection retains at most 101 ordered Conversation candidates. Exact Run commands use the pair `flow replay <conversation-id> <run-session-id> [--emit jsonl]`, `flow tail <conversation-id> <run-session-id> [--emit jsonl] [--no-follow] [--timeout-ms N]`, `flow resume <conversation-id> <run-session-id> [--emit jsonl]` and the reconciliation grammar above. Both ids are validated before filesystem access, and the Run must belong to that Conversation; pairing prevents substitution across Conversations.

Replay and Tail read only the addressed Run's validated event sequence. Two-id Resume accepts only an incomplete addressed Run and continues its linear authority; it does not select a branch or rewind effects. One-id Resume instead starts a new Run from the selected entry. A new Conversation continuation always starts a new Run.

JSONL Replay invokes the public callback-streaming path once per complete validated canonical record and does not retain the complete stream. The CLI uses the full-Run callback-streaming workload in [CV-17](flow-agent/benchmarks/M1_1_BUDGETS.md#conversations-and-run-logs) and remains byte-identical. Every public in-memory Rust replay entry point obeys [CV-16](flow-agent/benchmarks/M1_1_BUDGETS.md#conversations-and-run-logs), including in Human mode, and returns typed `ReplayOutputLimitExceeded { limit_bytes }` above that boundary.

Every new productive Run creates `recovery.jsonl` before its first runtime Event. Its first `flow-productive-recovery-v0` header binds the Conversation/Run ids, definition hashes, original typed root input, parent entry, event-clock base and compact inherited context. Later records form one ordered recovery snapshot prefix. Provider and Tool records bind the deterministic request hash to the already-durable terminal Run Log result; Phase records bind the Flow/Phase execution ids, iteration, typed-result object and loop decision; Transition records bind the selected forward sibling or fallthrough; steering records bind a message object to the Phase execution and the provider attempt it precedes; Flow records bind the invocation result; and one terminal record binds success/failure, the final compact context and cumulative event count. Values and context larger than a record use verified immutable Run objects. Each record, active snapshot and referenced value/object obeys the existing bounded storage contract; [PR-01/PR-02](flow-agent/benchmarks/M1_1_BUDGETS.md#productive-dispatch-reservation) apply it before productive dispatch. A complete LF-framed record is published only after file synchronization; exact Resume discards only an incomplete final line of the recovery, event and context logs while holding the Run lease ([ADR-0259](docs/adr/ADR-LOG.md)).

Each `flow-conversation-entry-v1` binds the 64-lowercase-hex hash of that Run's terminal recovery snapshot. One-id Resume reads and verifies only the selected terminal snapshot and its referenced compact-context object; it never scans ancestor event streams. A missing, non-terminal, oversized, corrupt, hash-mismatched or unsupported productive snapshot fails before provider or Tool dispatch. A productive Run without the required v0 recovery header fails closed rather than inferring execution memory from Events or Run Logs.

Exact productive Resume re-executes deterministic orchestration from the recorded root input while consuming and comparing the snapshot prefix and the existing canonical Event/context prefix. Recorded provider and Tool results are restored from their verified durable references and are never dispatched again, and recorded steering messages return at their boundary. The first boundary beyond the snapshot may perform new work only when no durable intent already exists. Definition drift, replay divergence, unused snapshot records, an unused completed attempt or any intent without a terminal result fails closed.

```mermaid
flowchart TD
  R[Runtime] --> W[Conversation writer]
  W --> E[Event and context JSONL]
  W --> N[Committed watermark]
  N --> D[Live reader]
  D --> C[Live client]
  E --> P[Replay reader]
  P --> Q[Replay client]
  E --> X[Exact Resume]
  L[Run Log] --> X
  S[Recovery snapshot] --> X
  X --> R
```

The finite recovery matrix is:

| Crash position | Recovery |
| --- | --- |
| Before provider or Tool intent | Snapshot is unchanged; exact Resume may issue that not-yet-started attempt. |
| After intent and before its terminal result | Attempt is uncertain; exact and one-id Resume fail before external dispatch. |
| After terminal result and before its recovery record | Matching request hash and durable result are promoted into the next snapshot record; the attempt is not redispatched. |
| Before or after an Event/context append | Deterministic replay either appends the missing canonical record or consumes an identical existing record; any difference fails. An incomplete final line is an uncommitted append: exact Resume drops it under the Run lease, while Replay and Tail ignore it. An immutable object of the Run holding a strict prefix of its digest's bytes is an interrupted write and is completed. |
| Before or after a status append to history or a Run Log, as recorded by its status transaction | A target shorter than its recorded append but longer than its recorded prior length is a torn append: recovery truncates it to that prior length under the lease, synchronizes it and abandons the transaction as if the append never happened (ADR-0259). Exact and one-id Resume run this recovery before they read the Run Log or history, so a cut intent is rolled back and its attempt may be issued, while a cut terminal result leaves its attempt uncertain. Any other length fails closed. |
| Before or after Phase result, loop or Transition publication | The pure decision is recomputed and then appended, or compared with the published boundary record. |
| Before or after recovery-record publication | An incomplete final suffix is uncommitted; a complete synchronized record is consumed exactly once. |
| Before terminal history append | Exact Resume completes/validates the terminal Event and appends the missing v1 entry from the terminal snapshot. |
| After terminal history append | The addressed Run is terminal; exact Resume performs no work. One-id Resume may create a child from the selected compact state. |


`history.jsonl` is the single append-only, filterable Conversation tree. Each canonical `flow-conversation-entry-v1` carries a unique `entry_id`, nullable `parent_entry_id`, `run_session_id`, committed `event_sequence`, canonical timestamp, terminal recovery-snapshot hash and `entry_type`: `checkpoint` for a productive root or `continuation` for a productive child. The root alone has no parent. Every non-root parent already exists, every pointer resolves to a committed event in an owned Run, and cycles, duplicates, dangling pointers or foreign Runs fail before continuation. Whole-history validation may use only the private per-command temporary index bounded by `PERFORMANCE.md` and protected by `SECURITY.md`; that index is never a durable Conversation format. Selecting an earlier entry changes the in-memory leaf; the next continuation creates a child in a new linear Run. Existing descendants remain in the same history file, and reopening defaults to the most recently appended leaf. Navigation changes Conversation context only: it never rewinds filesystem, process, network, provider or other external effects.

Each Run's event and context streams retain the record-preserving rotation and limits of the [safety envelope](PERFORMANCE.md#safety-envelope). Context manifests reference exact source bytes through verified objects under that Run's `objects` directory; immutable objects are stored once per digest within the Run. The complete Conversation owns its history and every referenced Run bundle. It preserves canonical history but cannot reproduce an external provider, matching registry, mutable environment or undeclared side effect.

`run-log.jsonl` is one canonical `flow-run-log-record-v1` append-only stream per Run. Its required first definition record carries `flow_definition_id`, `registry_hash` and `flow_definition_hash`; one-id Resume validates these values against the current selected registry before creating the continuation Run. Remaining records are keyed by productive dispatch-attempt identity, distinguish provider from Tool attempts, and are ordered by append. Every new provider attempt or provider-requested Tool call synchronizes an intent record before dispatch and a terminal-result record afterward; an intent without a terminal result is `uncertain` and two-id Resume never dispatches it automatically. Records otherwise carry the provider/Tool and attempt identity, lifecycle, outcome, timing, observed exit where applicable, output values or object references, classification and bounded error data. Credential exclusion follows [SECURITY.md](SECURITY.md#provider-authentication); definitive provider records may include the provider's direct message under the contract above. Per-Tool Run Logs are deterministic projections of Tool-attempt records, never separate authoritative files. Append/durability follows the definition or corresponding dispatch lifecycle checkpoint; replay and Resume reject missing, corrupt or contradictory records. The record, stream, projection and active-read bounds and the complete M1.1 evidence matrix are canonical in `flow-agent/benchmarks/M1_1_BUDGETS.md`.

Each Conversation has one canonical LF-terminated `status.json` record with schema `flow-conversation-status-summary-v0` and fields `conversation_id`, nullable `latest_entry_id`, `run_count` and `uncertain_attempts`. The complete stored record obeys [CV-15](flow-agent/benchmarks/M1_1_BUDGETS.md#conversations-and-run-logs). A missing, oversized, malformed, non-canonical, unknown-schema or identity-mismatched summary fails closed.

Summary mutation uses one identity-bound canonical `flow-conversation-status-transaction-v1` record at `.status-transaction.json`, also bounded by [CV-15](flow-agent/benchmarks/M1_1_BUDGETS.md#conversations-and-run-logs), under the conversation lease. It contains the exact before/after summaries and either the named stream append target with segment, prior length, appended length and SHA-256, or the named Run creation/reclamation target and its directory identity marker. Staging uses `.status-transaction.staged` and `.status-summary.staged`. Recovery examines only that bounded transaction and its named target, selects the summary matching whether the target mutation is present, synchronizes it and removes the transaction. A named append target longer than its recorded prior length and shorter than the recorded append is torn: recovery truncates it to the prior length, synchronizes it and treats the append as never applied (ADR-0259). Missing, unsafe, oversized, malformed, non-canonical, unknown-schema, contradictory or foreign recovery state, including a target shorter than its prior length or longer than the recorded append, fails closed; status recovery never scans retained history, Run Logs or Run inventories.

`flow sessions status` uses the default human output and the existing `--emit jsonl` selector. JSONL emits one versioned bounded page record with deterministic conversation order and per-conversation state. The record uses schema `flow-conversation-status-page-v0` and fields `schema`, `conversations` and optional `continuation_token`; each conversation has `conversation_id`, nullable `latest_entry_id`, `run_count` and `uncertain_attempts`. A page reads the bounded number of summaries selected by [CV-05](flow-agent/benchmarks/M1_1_BUDGETS.md#conversations-and-run-logs). Omitting `--continuation-token` reads the first page; a non-final page carries one opaque conversation-order cursor that the caller passes byte-for-byte to the next invocation through that flag, and the final page omits the token member. Tokens do not create a snapshot: later mutations may appear according to their current order. Invalid use is rejected. The M1.1 budgets in `flow-agent/benchmarks/M1_1_BUDGETS.md` select the page, output and summary limits; the corresponding boundary evidence must pass before productive behavior is enabled. Dormant storage policy is canonical in `PERFORMANCE.md`.

Flow Agent has no public Conversation deletion, retention, prune, force or background-maintenance command. Dormant data remains until the operator removes it outside Flow Agent.

M1.1 provides no HTML `/export` or GitHub-gist `/share` command and performs no export/share mutation or network upload; both, and Portable continuation, are [accepted targets](docs/concept/V-Spec_FlowAgent.html#accepted-target).

The private Workspace store contains `leases/session-ownership-v1/`. Operating-system file locks there provide exclusive host-local Conversation and Run authorities; the Workspace bucket already scopes every lease to one canonical path. A deterministic Fixture Run holds its session lease. A productive mutation holds the Conversation lease and, when mutating a Run, its Run lease, in that order. Each operation retains its complete lease set while serializing Run reservation, `history.jsonl` mutation and Tool reconciliation. Replay is read-only and Tail never truncates; both ignore an incomplete final line. Session ownership still gates an empty stream. The persistent `session.lock` leaf is observable only; creating, deleting or replacing it cannot grant or revoke ownership. Controlled return and process exit release leases in reverse order. No database owns session state or leases; a database may only index rebuildable metadata. Same-identity tampering limits are in [SECURITY.md](SECURITY.md#m12-tool-execution-trust-boundary). Empty-reservation rollback retains an identity-bound transient marker until Run construction completes or the next root or continuation reservation of that Run id reclaims it; retry removes only its bounded known partial inventory, while unknown content fails closed without deletion.

## M1 local append and live delivery

Runtime execution constructs each typed event, assigns its stable `event_id` and next per-session `sequence`, and canonically serializes it once. One asynchronous serial writer then owns each session's append order. For every event or ordered micro-batch it:

1. validates the constructed event against the active protocol version and expected session order;
2. appends the canonical bytes to the session's append-only log and confirms the process-level write;
3. updates the session's highest committed sequence and attempts a non-blocking live notification.

Notification never overtakes persistence. A failed write notifies any complete event prefix only after removing an incomplete suffix, then stops the writer before later events can pass it. Failed truncation reports no new readable prefix; successful truncation still reports the complete prefix if cleanup synchronization fails. If the failure prevents a terminal error event from being appended, the command returns the runtime/I/O failure status; successful cleanup leaves the prior log as a valid prefix.

Each caller-owned subscription has one pending wake-up slot retaining its earliest committed `sequence` and shared state containing the highest committed `sequence`; notifications carry no event payload. The producer updates that high-watermark after append and uses a non-blocking send. A full slot coalesces the wake-up, and a closed receiver is ignored, so a slow or disconnected consumer cannot block a run or another session. The core owns no caller transport, output task or arbitrary blocking writer. The CLI owns stdout; future adapters own their socket or IPC transport.

A receiver owns its last fully processed sequence cursor. It subscribes before replay, reads validated events where `sequence > cursor` from the authoritative log, advances the cursor only after processing each event, then drains/rechecks notifications until its cursor reaches the observed high-watermark before waiting again. The earliest pending sequence lets an operation-scoped projection exclude commits made before that operation without bypassing validation of the log. After producer join, final catch-up verifies the complete append-only authority segment by segment while delivering only the bounded suffix through the observed high-watermark; productive writers do not retain a second canonical JSONL copy for notifier-backed output. This closes the replay/live race: dropped and coalesced wake-ups lose no committed event. Session-log reads and notification state remain explicitly bounded. Network transports still must not claim exactly-once delivery.

Consecutive `message.delta` and `tool.progress` events share a bounded ordered micro-batch for at most 25 ms; the complete batch is appended before its per-event notifications. A semantic or terminal event closes any pending batch immediately. Append and notification are event-driven; only replay/tail clients poll the authoritative store when no live subscription is available.

Append-before-notification is distinct from machine/power-loss durability. A successful append means the ordered bytes have crossed Flow Agent's userspace buffering boundary into the local log; it does not mean one `fsync` per event. The writer flushes and synchronizes at `message.completed`, `tool.completed`, `tool.failed`, `tool.timed_out`, `session.paused`, `session.completed` and `session.failed`, and at least once per second while an active stream has unsynchronized events. High-frequency deltas may share these boundaries. M1 provides no remote replication, crash recovery on a new host or durable ownership lease.

Minimum v0 payload fields:

All listed payload fields are strings unless noted otherwise; string arrays are JSON arrays of strings. `role` is `system | user | assistant | tool`, `value` is a JSON number, `exit_code` is an integer and `data` is a JSON object.

- `session.*`: `reason` optional except failure events, where it is required.
- `flow.*`: `flow_definition_id` required; `flow_name` optional; `error` required for `flow.failed`.
- `phase.entered`: `phase_execution_id`, `phase_id`, `phase_name`, `phase_kind` (`leaf | composite`), positive `iteration`, `instruction_ids` and `tool_ids` (string arrays; empty when none).
- `phase.completed`: `phase_execution_id`, `phase_id`, positive `iteration` and typed `result`; the M1.1 emitter also records `phase_kind` and Boolean `will_repeat`.
- `phase.failed`: `phase_execution_id`, `phase_id`, positive `iteration` and `error`.
- `message.delta`: `message_id`, `role`, `content_delta`.
- `message.completed`: `message_id`, `role`.
- `tool.started`: `tool_id`, `tool_name`, `tool_kind` (`predefined-command | own-script`), `allowed_parameters` (string array of allowed parameter names), plus `attempt_id` for productive Tool calls.
- `tool.progress`: `tool_id`, `message`, plus `attempt_id` when the Tool lifecycle has one.
- `tool.completed`: `tool_id`, optional `exit_code`, plus `attempt_id` when the Tool lifecycle has one.
- `tool.failed | tool.timed_out`: `tool_id`, `error`, plus `attempt_id` when the Tool lifecycle has one.
- `artifact.logged`: `artifact_id`, `artifact_type`, `uri`.
- `attention.requested`: `request_id`, `reason`.
- `metric.sample`: `metric_name`, `value`.
- `error`: `code`, `message`, optional `data`. `execution_backend_unavailable` reports that productive execution is unavailable on this platform or that a Fixture resume lacks the explicit stub-model fixture profile; the failure occurs before provider or Tool side effects and cannot be followed by successful Flow/session completion.

## ACP binding (`flow acp`)

`flow acp` serves one T3 Code thread over the [Agent Client Protocol](https://agentclientprotocol.com) version 1: newline-delimited JSON-RPC 2.0 on stdin and stdout, at most 8 MiB per line. Meta-Harness registers an installed `flow` as the provider instance `flow-agent` ([V-Spec](docs/concept/V-Spec_MetaHarness.html#t3-stack), [ADR-0313](docs/adr/ADR-LOG.md)).

- `initialize` reports `loadSession` and text-only prompts and needs no authentication.
- `session/new` names the chat `chat-` and 32 lowercase hex digits; the first Run creates its Conversation under exactly that id. `session/load` reopens it. Both report one select config option, `flow`, listing up to 64 installed Flows by id and set to the Conversation's Flow once it exists; `session/set_config_option` changes it until then.
- `session/prompt` reads the first text block, or the text inside its last `<user_request>` element, and refuses more than 1 MiB. With no Run active, it starts the chosen Flow with the text as its string root input, continues the Conversation in a new Run when the last Run ended, or resumes an interrupted Run exactly with the text as a steering message.
- While a Run is active, `session/cancel` for the open session answers its prompt `cancelled` at once and asks the Run to pause, and the next `session/prompt` is a steering message of at most 1 MiB; at most 16 wait at once. The Run takes it after its running provider turn, records it in `recovery.jsonl`, emits it as a `user` message and passes it to the active leaf Phase's next provider turn; a Phase that has its result takes one more turn instead. A paused Run waits, without emitting `session.paused`, for the next message, even when an earlier one is still queued, and then takes them in order. A message no Run took starts the next Run after a Run that ended; after a failed Run, the prompt's error counts the messages not delivered.
- Refused with `-32602`: `session/new` or `session/load` while a Run is active, a second open prompt, a relative `cwd` and a `session/load` id not in the `chat-` form. A line that is too long or not JSON gets `-32700` with a null id; other methods get `-32601`.
- While Subflow instances run, a message beginning with `@<instance> ` steers that instance; an unknown name or an empty message is refused with the active names. Without running instances, such a message is ordinary text. Stop also pauses every instance, and any next message resumes the whole tree before it reaches its target.
- Updates: Phases and Subflow instances (`<Phase> › <instance>`) as `plan` entries, each agent message as one `agent_message_chunk` (a string result shown as its value, Tool-request summaries left out), Tools as `tool_call` and `tool_call_update`, and `error` events as text; the newest 256 updates made while no prompt is open follow when the next one opens. The prompt answers `end_turn` when its Run ends, or a JSON-RPC error.

## Subflow instances

A Phase's `subflows` start as one batch before its first provider turn (`start: each`) or per provider turn whose calls name `subflow-<flow>` with a text `input` (`start: llm`). A leaf Phase names each `llm` subflow once; its function name has at most 64 characters and is no Tool id of that Phase. The batch's instance list, then its results, are recorded in `recovery.jsonl` as `subflow-batch` and `subflow-outcomes` before use; exact Resume replays them, and a batch without results fails as uncertain. An `each` batch reaches the provider as one user message `Subflow results: [...]`; an `llm` batch returns each result as that call's `function_call_output`, as `{"name", "result"}` or `{"name", "error"}`.

Each instance runs as the hidden `flow subflow-run` in the parent Run's Workspace, as the first Run of the Conversation `<root-conversation>__<name>`. Parent and child exchange JSON lines on the child's stdin and stdout:

- Parent to child: `start` (conversation ids, name, flow, typed input) first, then `steer` (`target`, `text`), `pause`, `resume`, `cancel` and `names` answers.
- Child to parent: `name_request` (`id`, `workspace`, `conversation_id`, `flows`) for a nested batch, answered by `names` (`id`, `names` or `error`); `release` (names) for a batch that did not start; `instance` (`started`, or `finished` with `failed`); then one `result` (typed value) or `error`.

The root process numbers instances per subflow id across its whole tree. A failed instance without `continue_on_error` cancels its running siblings. A closed stdin ends the child's Run as cancelled.

## CLI exit status

- `0`: command completed successfully.
- `64`: command-line usage or input validation error.
- `65`: runtime, registry, policy, protocol, session-state or I/O failure, including controlled cancellation.
- `130`: explicit Unix Ctrl-C program exit outside the controlled first-interrupt path.

On the supported Unix targets, one process-wide coordinator orders Ctrl-C against the current operation:

- **Immediate exit:** Ctrl-C while waiting for a complete root request, after controlled cancellation or again during cleanup exits the complete program with `130`. A hard exit does not promise remaining cleanup or durable closure.
- **Controlled cancellation:** the first Ctrl-C while an operation is active, including while reading its inputs, claims controlled cancellation and returns `65`. A waiting provider observes cancellation; an active Tool asks the Executor leader to clean up and return terminal evidence, with bounded process-group KILL/reap as the fail-stop fallback.
- **Dispatch boundary:** cancellation claimed before a provider or Tool launch prevents dispatch; claimed after it, cancellation owns the in-flight effect. For an Executor Tool call the matching `Start` is that boundary: before it, Flow Agent drops the waiting Executor without native restriction setup or Tool creation; after it, cancellation owns the Executor cleanup and terminal-evidence path.
- **Commit boundary:** result serialization and object persistence remain cancellable. A completed attempt with its recovery record, and each successful Phase, Transition and Flow recovery or event boundary, commits atomically against Ctrl-C: cancellation that claims first records `cancelled` or prevents the boundary; a commit that claims first finishes its durable records before pending cancellation proceeds.
- **Results after cancellation:** a completed Tool result returned after cancellation is persisted as `cancelled` with its bounded stdout and stderr; an already non-successful Tool result retains its listed terminal classification and evidence while the session terminal remains `cancelled`. Missing or invalid post-dispatch Executor evidence leaves the Tool attempt uncertain even when the session terminal is `cancelled`. If cancellation wins after a provider result is durable and its message publication has begun, Flow Agent publishes the complete bounded response and exactly one `message.completed` before the cancelled failure lifecycle; it performs no later provider, Tool, Transition or successful Phase work.
- **Before a session:** cancellation that wins after productive activation but before session creation takes precedence over a concurrent fallible preflight error, returns `cancelled` and creates no session lifecycle events. Cancellation before Run creation writes nothing; cancellation during or immediately after its identity-bound transaction deterministically reclaims only that new Run and summary mutation before returning `cancelled`, without a lifecycle claim.
- **Completion race:** completion and cancellation race through one terminal claim; the winner persists its outcome. Ctrl-C after completion wins is deferred until the CLI has handled human stdout or the JSONL final catch-up, then the operation is disarmed.

## Canonical protocol JSON serialization (v0)

All protocol-owned JSON described as canonical uses one value serializer. This includes event envelopes, `flow-value-v0`, `flow-run-input-v0`, `flow-tool-result-v0`, provider-visible `flow-context-v0` values and `flow-conversation-entry-v1`.

- UTF-8 with no byte-order mark or insignificant whitespace.
- Object keys and string values are NFC-normalized, except text a contract refuses instead: [Executor](#m12-executor-protocol) arguments and environment values, and Building Block definition text ([authoring](#m11-authoring-cli-grammar)). Duplicate keys after normalization are rejected. Object members are sorted lexicographically by normalized Unicode scalar-value sequence at every level, including event `payload` and map payloads.
- Arrays preserve their schema-defined order.
- Emit printable non-control Unicode as UTF-8; escape only `"` and `\`, plus control characters using the shortest JSON escape.
- Numbers allowed by the owning schema are finite JSON numbers. Integers use base-10 with no leading zeros; non-integers use the shortest round-trippable decimal form; `-0` serializes as `0`. A `flow-value-v0` integer is the canonical decimal JSON string defined above and therefore follows the string rule, not this JSON-number rule.
- Literals are lowercase JSON `true`, `false` and `null`; `null` appears only where the owning schema explicitly allows it.

Canonical byte limits count only the serialized JSON value, excluding record framing. Golden streams, Fixture event streams and productive Run JSONL files store one canonical object per LF-terminated line and require a final LF. Inline values and standalone input/result documents add no framing byte. No export framing is defined. Byte-stable golden diffs compare these canonical bytes. Consumers may parse events structurally, but checked-in fixtures and persisted protocol documents do not choose their own normalization, ordering, whitespace or escaping.

## Contract rules

- **Versioned.** Each parser accepts only its declared current schema.
- **No isolation fields.** Flow definitions, authoring flags, compiled policy and Executor requests reject filesystem, network, runtime-profile and process-capacity fields as unknown, with no compatibility interpretation; `tool.started` payloads carry none.
- **Normalized events.** Adapters must map native agent events into the families above; do not leak native shapes. Exception: the Meta-Harness service gives Liquid's agent surface its own session model, translated from T3 Code's thread events (ADR-0281, ADR-0297).
- **Artifact contract over runtime parity.** Agents differ in runtime semantics; they must agree only on this message contract.
- **Deterministic ordering within a session.** A participant must follow the event envelope's `sequence` rule per session.
- **No exfiltration via protocol.** Events and future commands carrying writes are subject to the security policy in `SECURITY.md`.
- **No private-store or implicit co-location coupling.** A protocol client must not infer shared filesystem/process access from API reachability. All cross-tool state is addressed by IDs and public surfaces; a tool never reads another tool's local store directly. The only deliberate process co-location is Meta-Harness's own agent executor supervising whole CLI agents on the same host. Remote Liquid/Meta-Harness clients remain possible without remote agent-process ownership.

## Implementation constraints

The `proto` v0 implementation must serialize these JSON event envelopes for JSONL output, local logs and future JSON-RPC event delivery without adding co-location assumptions. Control methods stay separate from runtime events; do not add `cmd.*` event names.
