# Testing

## Test economy

Test only regressions a person or agent could experience. Guard data, functions, targets, [protections](SECURITY.md), permissions, keyboard and screen reader access, crashes, hangs, installation and updates. Check facts that matter, including refusal reasons, without fixing wording, appearance or implementation. Run the [release performance check](PERFORMANCE.md#release-performance-check) before release. Only speed changes need their own numbers.

## Behavioral gates

Use the [milestone criteria](PLAN.md) plus these checks.

- **Meta-Harness.** Exercise the real service headlessly via both local and authenticated remote clients, including the registry and event/transcript streams. Test [M2](PLAN.md#m2--meta-harness-mvp) host ownership, shared configuration, approval and audit. Track [AgentPulse](PLAN.md#agentpulse--last-roadmap-item) in CI once its formulas are decided.
- **Liquid M3.** Test deterministic first Block creation, Page/Block schemas, View order in flow and Arrange mode, shared state versus duplication, typed Connections, recoverable last-View cascades through Connections and Automations, and focused mobile editing retaining every Block. Layout grants no authority.
- **Access and History.** Exercise discovery, reads and external CLI/API edits. Roles deny unlisted operations even on full replicas. Apps and MCP adapters stay within capabilities. Prove every write surface uses the mutation pipeline, emits subscribed events and records actor and origin. Exercise agent-edit reversal and version restoration (ADR-0250).
- **Replication.** Verify opted-in headless access, stable resource IDs, resource-addressed changes, central convergence, concurrent field values (ADR-0238) and refusal of incompatible versions. Test approval, Workspace recovery keys, area-key rotation and device/agent revocation across reachable crashes without losing data access. Selective replication awaits a finite closure contract after M3.
- **[Client architecture](docs/concept/liquid-client-architecture.md).** Page Table reads, bound bridge payloads and release subscriptions on close. Kill after acknowledgement and during sync. Preserve acknowledged changes and reconnect through CRDT merge without snapshot resets or lost local edits.

## Development toolchain

Use [Node](.node-version) and [pnpm](package.json) pins for development and CI. Watershed ships no Node runtime of its own, since pinned T3 already brings one. Ubuntu also tests tooling and HTML rendering at the declared Node minimum. [The Python launcher](scripts/run-python.mjs) checks for Python ≥3.11 (TOML) without installing it.

Run from the root with a private target directory. Stop if any prerequisite fails. [The runner](scripts/run-isolated-rust-test.mjs) gives each executable a temporary private `WATERSHED_TEST_USER_HOME`, preserves the parent environment and cleans up. For Cargo tests pass `--config .cargo/test-isolation.toml`. Nextest needs the runner inline; it [ends a test](.config/nextest.toml) that runs far longer than the longest, and the runner ends what that test started. A workspace test build also makes the App worker; before tests of single packages and Flutter tests build it into the same target with `cargo build --locked --workspace --all-features --bin liquid-app-worker`.

```sh
export CARGO_TARGET_DIR="$PWD/target"
META_HARNESS_T3="$(node scripts/install-t3.mjs "$CARGO_TARGET_DIR/t3")"
export META_HARNESS_T3
cargo nextest run --config 'target."cfg(all())".runner = ["node", "../../scripts/run-isolated-rust-test.mjs"]' --locked --workspace --all-targets --all-features
```

For the Unix launcher trial contract, use the same `META_HARNESS_T3` for both installation versions. To rerun offline, keep the verified executable and run `cargo --config .cargo/test-isolation.toml test --locked -p meta-harness-cli --test t3_contract upgrade::` with that variable exported. Each trial creates its own Meta-Harness and T3 databases in a temporary home. Never point a trial at retained user data.

The files in `liquid/liquid-core/tests` form one test program, which builds and links once. Name each new file in [all.rs](liquid/liquid-core/tests/all.rs), or a test there fails; run one file with `--test all <file>::`.

Build Flutter desktops on their [target OS](PLATFORMS.md). Before a macOS or Linux build, run `node scripts/install-viewers.mjs` to install the pinned [viewers](liquid/viewers.lock). Both builds check the installed files against their inventory. macOS needs full Xcode (free Apple ID) except for Rust core tests, Flutter tests and analysis. Windows needs Visual Studio's Desktop development with C++. Linux needs clang, CMake, Ninja, pkg-config and GTK 3, WebKitGTK 4.1 and Enchant 2 headers (`libenchant-2-dev`). Spelling tests use the ten [CI dictionaries](.github/workflows/ci.yml). The [Web embed and preview tests](liquid/app/linux/test/run.sh) use Xvfb, headless Weston and Sway with a session bus and the WebKit sandbox. Input and media tests need xdotool, wl-clipboard, PulseAudio with its utilities and GStreamer tools with the good plugins. Only the test executable can check each network protection on its own. Android needs its SDK on any of these systems. SQLCipher uses CommonCrypto on macOS and builds OpenSSL elsewhere with Perl and make (Windows nmake). After key storage changes run `cargo --config .cargo/test-isolation.toml test -p liquid_bridge -- --ignored keychain` on each desktop target. CI lacks a keychain.

Flutter builds including tests compile the bridge via native_toolchain_rust and rustup, hence the duplicate [Rust pin](liquid/liquid-bridge-library/rust-toolchain.toml). The hook builds into the root `target`, which the macOS app's worker build shares: without optimization for `flutter test`, as release for every app with cross-crate optimization off for Debug. Hooks record forwarded variables in `.dart_tool/hooks_runner` and verbose output. Keep `PATH`, `HOME`, proxy settings and `CCACHE_`, `DOTNET_`, `NIX_`, `NUGET_` and `CONAN_` variables credential-free. Check flutter_rust_bridge maintenance (one main maintainer, releases and issues) on each Rust or Flutter pin change.

### App tests on the real core

`flutter test` builds the bridge library with its [test entry](GLOSSARY.md) through [the hook](liquid/app/hook/build.dart), once per checkout and again when Rust sources change, so no test runs on an old library. App tests run on the real Rust core, because a Dart copy of it could drift unseen. Rejected: scenario files shared with a fake check only what they cover; integration tests on the built app are slow and keep the fake. Test replicas never wait for the disk.

- `CoreKit` in [core_kit.dart](liquid/app/test/core_kit.dart) shows a Page made of parts. `kit.id('amount')` gives the real ID of a named field, row or option, `kit.change` writes as from elsewhere and `kit.core` reads the core.
- [CoreWorkspace](liquid/app/test/core_workspace.dart) opens a fresh Workspace and forces only what the core cannot produce on demand: held (`gate`, `holds`), late (`deferReads`), refused (`refuse…`) and replaced (`answers`) answers. It never computes one. `agent` runs a `liq` command as the built-in agent and `pass` lets time pass for the core.
- Answers arrive without real waiting, so `pump` and `pumpAndSettle` behave as usual. Never add `runAsync` or a delay for the core.
- Wait for work outside the core, such as decoding a picture, with `answer` in [focus_kit.dart](liquid/app/test/focus_kit.dart), never for a fixed time. Before checking that something did not happen, wait for a sign that the work ended.

The `css_conformance` tests lay out and paint each case in `liquid/app/test/css_conformance/cases/` through the App worker and compare it with Chromium's recorded result in `expected/`. They need the App worker (the gate builds it), but no browser. `known.txt` lists the cases that differ on Linux only, each with what differs (`elements`, `lines`, `layout`, `painting`) and why; everything else about them is still compared, and one that starts to match fails until it leaves the list. On macOS no case may differ, and the gate also compares what the app's own renderer (`--enable-impeller`) paints; a case with `screen` runs only there. In the test tool, not in the app, that renderer leaves a line across a layer that multiplies; such cases stand in `drawing`, which runs without it. The reference holds only points where Chromium's GPU and software raster agree within 2 of 255; elsewhere they differ by up to 7, and by up to 15 behind blurred glass. Liquid may differ by 5, on the app's own renderer by 7. `CSS_DIFFERENCES=1` prints the listed differences and `CSS_PICTURES=<folder>` saves what Liquid painted. Record new cases with `node scripts/css-reference.mjs`.

`liq app render` crosses two processes, so one ignored macOS test drives it through a running Liquid, with a home, Workspace and keychain of its own. After `flutter build macos --profile` and `cargo build --release -p meta-harness-cli`, set `META_HARNESS_T3` and run:

```sh
LIQUID_APP=<built Liquid.app> META="$CARGO_TARGET_DIR/release/meta" \
  cargo --config .cargo/test-isolation.toml test -p liquid-cli --test render -- --ignored
```

`node scripts/app-locales.mjs` writes the language table of Apps from Chromium and compares every format Apps accept with Chromium; `--check` only compares.

`node scripts/css-pages.mjs <folder of Apps>... --out <folder>` compares whole Apps with Chromium on a Mac: boxes, lines of text and pixels at 390 and 760 px, light and dark, on a 2x screen, drawn by the macOS app's renderer. Build it first with `liquid/app/tool/app-lab build`. The limits are in [pixels.dart](liquid/app/test/css_conformance/pixels.dart); a spot counts only where Chromium's GPU and software drawing agree. A second run continues where the first stopped; another Chromium, palette or time zone records anew, and `--record` does only that. `report.html` in the output ranks the causes beside both pictures. Apps whose number is divisible by three stay unseen without `--unseen`, for a final check on Apps nobody tuned for.

### Symbols of released programs

Release packaging strips local symbols where supported. Keep the symbol files with the matching release and architecture. Crash reports need image addresses for symbolization.

| Program | Names lie in | Read an address with |
|---|---|---|
| Liquid on macOS | `*.dSYM` in `liquid/app/build/macos/Build/Products/Release` | `atos -o <file in the .dSYM> -l <load address> <address>` |
| Meta-Harness on macOS | `symbols/*.dSYM` beside the archive | the same |
| Liquid on Linux | `<package>.symbols/*.debug` beside the `.deb` | `addr2line -fe <file> <image-relative address>` |
| Meta-Harness on Linux | `symbols/*.debug` beside the archive | `gdb`, or `addr2line -fe <file> <address>` |
| Meta-Harness on Windows | `symbols/*.pdb` beside the archive | WinDbg or Visual Studio |

## CI

[Workflow](.github/workflows/ci.yml) and [path selection](scripts/ci-product-scope.mjs) define mandatory jobs and packages. Verify actual results for the latest PR head before merge. Every selected gate must pass. Manual runs omit the macOS jobs. New PR updates supersede earlier runs. Main keeps each run. [CI reuse](#ci-reuse) skips jobs that passed on the same tree. Keep `[skip ci]` out of PR titles, bodies and final commits or required results may never appear.

- PR selection compares the merge result with the base tip it merges into; a path no rule names selects every job. Required job names remain present for every change and pass only if each job passed or was unselected.
- Changes limited to [repository agent setup](AGENTS.md#conventions) run no gates. Documentation alone or alongside setup runs tooling tests, HTML rendering and offline links only; links to this repository's `main` are read from the checkout; a non-gating job checks external links. Only documentation gates may consume Markdown or HTML. Links exclude repository setup.
- Product checks cover Linux x86_64 and macOS ARM64, with native Windows Server 2025 Meta-Harness contract tests against pinned T3, a native macOS installer check and a mandatory macOS Liquid build when selected. Host-independent checks run on Linux only. Local cross-builds cannot replace these.
- Linux splits the Rust and the Flutter tests over several machines, the shards. One job per language merges their coverage, judges it by the same threshold and fails unless every shard reported; the Dart one also requires every test file to have run once. Changing a shard count means changing the matrix and the job names in [CI reuse](scripts/ci-main.mjs).
- The Linux shards run every Flutter test. macOS repeats only those that depend on the platform: [the gate](scripts/gate.mjs) finds each test file that itself names the host (`Platform.`, `@TestOn`, `testOn:`), starts a process or uses files at a path made at run time. Use in a shared kit does not count. `core_workspace_test.dart` always joins them, because it proves that the Mac's bridge library loads; the core's behavior on macOS is covered by its Rust tests. A test that is skipped on Linux outside this set, or skipped on macOS within it, fails the gate, so none runs nowhere.
- The Linux shards run every Rust test and judge the coverage on every pull request. macOS repeats there, without coverage, the tests of the packages the change can affect, dependents and [readers of files outside their package](scripts/ci-product-scope.mjs) included; a path nothing owns selects all. Coverage on macOS is judged only when main runs macOS Rust itself: when its cache is missing, as after a dependency change, or when nothing proves the run.
- At most five macOS runners serve the organization at once, so a pull request takes at most two; add steps to those jobs, not jobs.
- [`mac-check`](scripts/mac_check.py) runs a macOS job on a Mac: `node scripts/run-python.mjs scripts/mac_check.py macos-liquid` takes the steps from the workflow and refuses what it does not know, other tools than the pinned ones, a tree with changes and a commit without `--base` (`origin/main`). The result names the commit, base and tree it holds for and every step that did not run. It counts the font and keychain questions of macOS that appeared during the run and still wait; it never closes or answers one.
- The macOS app tests run in a Liquid that starts no engine and has its own identifier, so they never use an installed Liquid's web storage, settings or keychain; they refuse to start otherwise. Benchmarks open Workspaces [in their own home and keychain](liquid/app/benchmarks/own_home.dart). In both, reading a key macOS would ask about fails instead. macOS asks again for each new development build that opens this account's Workspace, so start a built Liquid for a trial only with its own `HOME`, `CFFIXED_USER_HOME` and keychain. A step that runs only on GitHub's machines shows that the built app comes up.
- CI checks a macOS app whose own crates are unoptimized; its foreign crates come optimized from the cache. When main runs the macOS Liquid job, it also builds, checks and starts the app as released. PR checks and local `mac-check` omit that release build. On main it follows a change of the build hook, the worker build, the Xcode project, entitlements, profiles or foreign crates; otherwise CI reuse may skip it.
- Caches hold only build outputs, and only `main` writes them. [The key of Rust builds](scripts/rust_build_key.py) uses the toolchain, profiles, locked external packages and dependency declarations. Local version bumps keep the key, but forwarding a feature can change it. Cargo checks fingerprints on each invocation. Downloaded toolchains and sources are verified on every run. The `Runtime summary` job reports each job's and step's minutes; timings never fail a gate.
- **Coverage.** Minimum 85% lines for Rust workspace and Liquid Dart (`flutter test --coverage`). The 85% floor applies to the whole Rust workspace and the whole Liquid Dart app. Below it, add only meaningful behavior or regression tests, never coverage-only ones, and still remove worthless tests. Within that minimum coverage may drop. Each group of deleted tests names its benefit, and the last test that guards security, data loss, a permission or a rule of [SECURITY.md](SECURITY.md) stays. Retain exclusions for generated/FFI/CLI glue (Dart `lib/src/rust/`, `*.g.dart`, `lib/src/session/backend.dart`). Region/function coverage is secondary. Coverage percentages never justify removing a required behavior test. Load `cargo llvm-cov show-env` before cleanup per [external test instructions](https://github.com/taiki-e/cargo-llvm-cov/blob/v0.9.1/README.md#get-coverage-of-external-tests) and [CI contract](tests/test_ci_toolchain_contract.py).

### CI reuse

[CI reuse](scripts/ci-main.mjs) does not repeat a group of jobs that passed on the same Git tree in our own workflow and repository, because 34 of 55 pull request runs repeated a green one. The groups are Checks, Linux Rust, Linux Liquid, Windows, macOS Rust and macOS Liquid.

| Run | Counts as proof | Can skip |
|---|---|---|
| Pull request from this repository | a run on request | Linux Rust, Linux Liquid, Windows |
| Push to main | the run of the squashed pull request with the same base, or a run on request | every group; from a run on request only those three; a group whose main cache is missing runs, and macOS Liquid after a change that only [the released app](#ci) builds |

- A run counts only if it ended, began at most 24 hours ago and has every job of the group green in its last attempt. Of several runs on request for a tree only the one whose last attempt began latest counts.
- Main reuses macOS Rust, of which a pull request ran only the affected part, only if main's newest run that did not skip that job is green; until then it runs in full. An unaffected package meets a new runner image only at the next full run.
- The tree covers the workflow, the selector, the gate, the lockfiles and the tests, so the same tree means the same checks. A skipped job proves nothing for a later run.
- Every selected job runs for a pull request from a fork, for a change of a workflow, `ci-main.mjs`, `ci-product-scope.mjs` or `gate.mjs`, and whenever a lookup fails or a result is in doubt.
- Only the step that looks up runs gets the job's read-only token, never for a fork. The repository is public and the steps of our own pull requests already had that token. Check names, ruleset and permissions stay as they were.
