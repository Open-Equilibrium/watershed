# Testing

Verification strategy. Tests enforce product behavior and the boundaries in `SECURITY.md`; fixed workloads provide the observational evidence defined by `PERFORMANCE.md`. Definition of Done (see `AGENTS.md`) requires both where relevant.

## MVP boundary

Tests must not require Watershed-owned project-history/VCS behavior ([SECURITY.md](SECURITY.md#mvp-vcs-boundary)).

## Test economy

Protect meaningful functionality from every milestone, including behavior established earlier. Each test must cover a distinct function, contract, risk or regression. Prefer compact table-driven or end-to-end cases and shared setup over line-by-line tests. Do not test that an unimplemented function or absent surface remains absent. A negative test is justified only when an implemented function or branch must reject a state reachable through other implemented behavior. Coverage remains a gate, not a reason for redundant or coverage-only tests.

## Layers

- **Unit/integration per crate** — standard Rust tests run with `cargo nextest` for deterministic, process-isolated execution (no shared-state leakage between tests) and flaky-test detection.
- **Runtime storage isolation** — `cargo test` loads `.cargo/test-isolation.toml`; `cargo-nextest` receives the same runner setting inline because it owns test execution. The child runner gives each launched test executable an explicit private `WATERSHED_TEST_USER_HOME`, leaves the parent environment unchanged and removes the home afterward.
- **Control-plane tests (Meta-Harness)** — Meta-Harness runs headlessly without Liquid; its CLI/API/service exposes the session registry and event/transcript streams; at least two host-local agents share one normalized session/event model; cross-host process-control attempts are rejected; shared config resolves without duplicate per-agent config directories. Clients exercise the same public API over the local or authenticated remote connection, not a duplicate backend.
- **Config-write audit tests (Meta-Harness)** — every configuration change yields an audit entry and takes effect only once approved.
- **Workspace history & agent-edit tests (Liquid)** — action-history, revert and Restore version behavior (ADR-0250); Page/Block mutation schema; Block View and typed Connection behavior; external-agent CLI/API mutation; permission denial; actor/origin attribution; workspace event subscription; and a no-hidden-writes test proving every UI/CLI/API/Liquid-AI/external-agent/sync write passes through the mutation pipeline and records an action. Liquid's workspace history is a workspace VCS over its own data, not a project-code VCS.
- **Key-management tests (Liquid, planned M3)** — device approval, recovery through a recovery key held by the person or their company, area-key rotation and device or agent revocation, each through its reachable crash boundaries, never losing access to existing data (ADR-0228).
- **Performance evidence** — fixed workloads follow the [evidence convention](PERFORMANCE.md#evidence-convention).
- **Coverage gate** — line coverage has an **85% minimum** (ADR-0350) enforced by the canonical steps in [CI](.github/workflows/ci.yml); merge blocks below 85%. Outside the ADR-0350 test cut, independent same-platform checks require a drop of at most 2 percentage points and retention of at least 98% of baseline coverage. Exclusions stay unchanged. Liquid changes measure the workspace; Liquid's Dart line coverage (`flutter test --coverage` in `liquid/app`) has the same minimum, excluding generated code (`lib/src/rust/`, `*.g.dart`) and the FFI-backed session glue `lib/src/session/backend.dart`. Generated/FFI/CLI-arg-glue code may be excluded so coverage measures meaningful logic; region/function coverage remain secondary signals. Coverage percentages never justify removing a still-required behavior test.

Milestone pass/fail criteria and DoD are canonical in [`PLAN.md`](PLAN.md).

## Liquid MVP pass/fail (M3)

In addition to the staged M3 DoD in `PLAN.md`, Liquid must prove: deterministic first-action Block creation; flow and Arrange mode preserve canonical View order; synchronized Views share Block state while duplicate creates a new Block; last-View deletion follows the decided Connection/Automation cascade and is recoverable through History; layout never grants Connection or permission access; allow-only Roles deny unlisted Liquid actions and discovery/read requests even though an authorized device's full plaintext replica may contain those resources; mobile retains every Block with focused editing for complex Views; App code and MCP adapters cannot exceed declared capabilities; every write surface records an Action; external-agent changes can be reverted; replicas converge through the central Sync Server; headless replicas receive only opted-in Workspaces; replicated resources keep stable identities, changes remain resource-addressed and incompatible sync versions fail closed; ADR-0250 history and recovery and the ADR-0238 merge behavior work; and the [client architecture](docs/concept/liquid-client-architecture.md) rules hold: editing one Block rebuilds and repaints no other Block, Pages build only viewport Views, bridge payloads stay bounded, killing the app after acknowledgement or during sync loses no acknowledged change, reconnection never resets local state to a remote snapshot or drops unsynced local changes outside the CRDT merge, Table Views read bounded pages and closing a View releases its subscriptions. Selective authorized-resource replication is not an MVP gate and requires a later finite closure contract before implementation.

## AgentPulse as a quality gate

The [AgentPulse metrics](PLAN.md#agentpulse--last-roadmap-item) are tracked in CI once their formulas are decided in [D-010](docs/decisions/open-decisions.html#d-010).

## Development toolchain

Node is a dev/CI-only toolchain for documentation gates (HTML rendering and link-manifest generation), the Node advisory audit, the runtime package review gate, the Rust test-isolation runner, the cross-platform Python launcher and the installer of the pinned T3 Code release for the contract tests. `package.json#engines.node` defines the supported Node range; [`.node-version`](.node-version) pins the reproducible development/CI version and `package.json#packageManager` pins pnpm. Ubuntu CI additionally exercises the repository tooling and HTML rendering at the declared Node minimum after the pinned gates. Watershed ships no Node runtime of its own; the pinned T3 Code release brings its own (ADR-0001).

Repository tooling requires Python 3.11 or newer for its standard-library TOML parser. The launcher verifies this before running a script and reports missing prerequisites without installing them.

Liquid clients use Flutter, which builds desktop apps only on their own operating system. Each Liquid target in [PLATFORMS.md](PLATFORMS.md) needs:

| Target | Build host | Toolchain |
|---|---|---|
| macOS | macOS | Xcode; installing it requires a free Apple ID. Command Line Tools alone lack `xcodebuild`, `actool` and `ibtool`. |
| Windows | Windows | Visual Studio with the "Desktop development with C++" workload |
| Linux | Linux | clang, CMake, Ninja, pkg-config and GTK 3 development headers |
| Android | Linux, macOS or Windows | Android SDK |

`liquid-storage` compiles SQLCipher from source (ADR-0237); on macOS it uses Apple's CommonCrypto, elsewhere it also compiles OpenSSL (ADR-0319), so Linux, Windows and Android hosts also need Perl and make, and Windows uses Visual Studio's nmake instead of make. CI hosts have no keychain, so the bridge's keychain test is ignored; run `cargo test -p liquid_bridge -- --ignored keychain` by hand on each desktop target whenever how the key is stored changes. The bridge and core App tests run the `liquid-app-worker` binary from the same target folder, so run `cargo build -p liquid-app-runtime --features worker,unconfined-for-tests` before them.

Every Liquid build, including `flutter test`, also compiles the Rust bridge in a Dart build hook through native_toolchain_rust, not cargokit and CocoaPods, using rustup with the toolchain pinned in `liquid/liquid-bridge/rust-toolchain.toml`, which therefore deliberately repeats the root Rust pin (ADR-0213). Flutter passes hooks only a few environment variables, such as `PATH`, `HOME`, proxy settings and those starting with `CCACHE_`, `DOTNET_`, `NIX_`, `NUGET_` or `CONAN_`, and records them in `liquid/app/.dart_tool/hooks_runner` and in verbose output; keep credentials out of all of them on build hosts. flutter_rust_bridge has one main maintainer, so every Flutter or Rust pin update also checks its recent releases and open issues for whether it is still maintained (ADR-0217). Without Xcode, a Mac still runs Rust core tests, `flutter test` and `flutter analyze`. Native CI hosts can supply the other desktop builds.

## CI

- CI runs for every push to `main` and every pull request update, which cancels the update's earlier run; a topic branch without a pull request runs it on request (`workflow_dispatch`).
- Gates run in parallel jobs per product. [The scope script](scripts/ci-product-scope.mjs) selects products from the paths a change touches. Every selected product runs the workspace lint and advisory gates and the workspace tests; Liquid adds its Flutter, bridge, key helper, macOS app test and own coverage gates. Required job names remain present for every change and pass only when every job passed or was not selected. Changes limited to [repository agent setup](AGENTS.md#conventions) run no gates. Changes limited to that setup and Markdown or HTML files run only the documentation gates: repository tooling tests, HTML render and documentation links; only these gates may read Markdown or HTML files. Manual runs retain every gate; pull requests compare their complete change against the base commit. Documentation-link inputs exclude repository agent setup.
- A newer push to a topic branch or update of a pull request cancels its earlier run; every main commit keeps its own. A push whose newest commit message contains `[skip ci]` starts no run, so use it only for intermediate pushes: a pull request's newest commit must run CI, or its required checks never report. Pull request titles and bodies never contain `[skip ci]`, because the squash commit on main takes them over.
- CI covers the complete workspace on Linux x86_64 and macOS ARM64. Meta-Harness also runs its crates' tests against the pinned T3 Code on Windows 11 (`windows-2025`), required through the gates. Windows CI for the other products waits for their Windows consumers ([PLATFORMS.md](PLATFORMS.md)).
- Mandatory gates and their package selections are canonical in [CI](.github/workflows/ci.yml).
- The Liquid macOS app build is a required step of the macOS Liquid job.
- Coverage loads `cargo llvm-cov show-env` **before** workspace cleanup, as the tool's [external-test instructions](https://github.com/taiki-e/cargo-llvm-cov/blob/v0.9.1/README.md#get-coverage-of-external-tests) require; the [CI contract tests](tests/test_ci_toolchain_contract.py) guard this ordering.
- A local cross-build or a Windows editor session cannot substitute for the pushed branch's CI gates. Verify their actual CI results with `gh`.
- Block merge on any mandatory gate failure; observed timing, throughput or RSS values do not fail the gate.
