# Watershed

Watershed is an **AGPL/free-software AI-native work platform** for measurable and reversible agent work. Its independently usable Meta-Harness and Liquid layers and their integration model are in [VISION.md](VISION.md).

Flow Agent lives in [its own repository](https://github.com/Open-Equilibrium/flow-agent).

## Project status

Nothing is released yet. Milestones and open work: [PLAN.md](PLAN.md). Each product's release targets, current capabilities and required verification: [PLATFORMS.md](PLATFORMS.md); compilation alone is not a support claim.

## Repo layout

```
meta-harness/ host-scoped control plane for local CLI agents: meta-harness-core
              (service, T3 Code client, configuration) and meta-harness-cli (meta)
liquid/       local-first Page/Block workspace and app-building product
docs/         governance, specs, decisions
```

Current crate dependencies are mapped in [`docs/architecture.md`](docs/architecture.md).

## Build and test

From the repo root:

```console
cargo build --locked --workspace
cargo nextest run --config 'target."cfg(all())".runner = ["node", "../../scripts/run-isolated-rust-test.mjs"]' --locked --workspace --all-targets
```

## Topic index

Each topic's canonical home; other files link there.

| Topic | Canonical home |
|---|---|
| Why and how the products fit together | [VISION.md](VISION.md) |
| Milestones and open work | [PLAN.md](PLAN.md) |
| Terms | [GLOSSARY.md](GLOSSARY.md) |
| Agent host and headless replica | [Liquid V-Spec: sync](docs/concept/V-Spec_Liquid.html#sync) |
| Harness governance | [SECURITY.md](SECURITY.md#meta-harness-agent-sessions) |
| Harness configurations | [Meta-Harness V-Spec](docs/concept/V-Spec_MetaHarness.html#config); editing in Liquid (Capabilities): [Liquid V-Spec](docs/concept/V-Spec_Liquid.html#permissions) |
| Meta-Harness service, its API and `meta` | [Meta-Harness V-Spec](docs/concept/V-Spec_MetaHarness.html#surfaces); trust: [SECURITY.md](SECURITY.md#meta-harness-service-and-configuration) |
| Installing Meta-Harness | [meta-harness/README.md](meta-harness/README.md#install) |
| Remote access, pairing and host links | commands: [meta-harness/README.md](meta-harness/README.md#remote-access-and-host-links); mechanism: [Meta-Harness V-Spec](docs/concept/V-Spec_MetaHarness.html#orchestration); trust: [SECURITY.md](SECURITY.md#meta-harness-service-and-configuration) |
| Moving a session to another host | mechanism: [Meta-Harness V-Spec](docs/concept/V-Spec_MetaHarness.html#host-move); trust: [SECURITY.md](SECURITY.md#meta-harness-agent-sessions) |
| Orchestration of agents | [Meta-Harness V-Spec](docs/concept/V-Spec_MetaHarness.html#orchestration) |
| Durability | [Meta-Harness V-Spec](docs/concept/V-Spec_MetaHarness.html#durability) |
| Session record export | [Meta-Harness V-Spec](docs/concept/V-Spec_MetaHarness.html#boundary) |
| MVP VCS boundary, Git integration and checkpoints | [SECURITY.md](SECURITY.md#mvp-vcs-boundary); target: [Meta-Harness V-Spec](docs/concept/V-Spec_MetaHarness.html#git-integration) |
| Another agent harness, as a T3 Code provider | [Meta-Harness V-Spec](docs/concept/V-Spec_MetaHarness.html#t3-stack) |
| Liquid sync, replicas and areas | [Liquid V-Spec](docs/concept/V-Spec_Liquid.html#sync) |
| Roles and grants | [SECURITY.md](SECURITY.md#liquid-workspace-access--external-agent-edits); target: [Liquid V-Spec](docs/concept/V-Spec_Liquid.html#agent-grants) |
| Liquid agent skills, the liq link and the built-in thread | [client architecture](docs/concept/liquid-client-architecture.md#agent-skills-and-the-built-in-thread) |
| Liquid Pages, Blocks and Tables | [Liquid V-Spec](docs/concept/V-Spec_Liquid.html#model) |
| Liquid Repository Sources, View tabs and Read through | [Liquid V-Spec](docs/concept/V-Spec_Liquid.html#repository-sources) |
| Apps, App SDK, App kit, Block SDK and MCP adapter | [Liquid V-Spec](docs/concept/V-Spec_Liquid.html#apps) |
| Workspace channel | [client architecture](docs/concept/liquid-client-architecture.md#workspace-channel); trust: [SECURITY.md](SECURITY.md#liquid-workspace-access--external-agent-edits) |
| App Runtime: build, confined worker, host channel and limits | [client architecture](docs/concept/liquid-client-architecture.md#app-code); code: [liquid-app-runtime](liquid/liquid-app-runtime/Cargo.toml) |
| History and Workspace CLI/API | [Liquid V-Spec](docs/concept/V-Spec_Liquid.html#history) |
| Liquid client architecture | [docs/concept/liquid-client-architecture.md](docs/concept/liquid-client-architecture.md) |
| Implementation architecture | [docs/architecture.md](docs/architecture.md) |
| Dependency updates and the monthly dependency audit | [SECURITY.md](SECURITY.md#supply-chain) |
| Platforms and Windows | [PLATFORMS.md](PLATFORMS.md) |
| Testing and CI gates | [TESTING.md](TESTING.md#ci) |
| Performance evidence | [PERFORMANCE.md](PERFORMANCE.md#evidence-convention) |
| Design guidelines and tokens | [docs/design/guidelines.md](docs/design/guidelines.md) |
| Liquid Browser tab and its WebView boundary | [SECURITY.md](SECURITY.md#liquid-browser-tab) |
| Markdown import and export | [V-Spec](docs/concept/V-Spec_Liquid.html#markdown) |
| Rules for contributors and agents | [AGENTS.md](AGENTS.md), [CONTRIBUTING.md](CONTRIBUTING.md) |
| Open decisions | [docs/decisions/open-decisions.html](docs/decisions/open-decisions.html) |
| Accepted decisions | [docs/adr/ADR-LOG.md](docs/adr/ADR-LOG.md) |
| License | [License](#license) |

## License

Watershed-authored files are free software, licensed under the GNU Affero General Public License, version 3 (SPDX-License-Identifier: `AGPL-3.0-only`) unless otherwise stated. The full license text is in [LICENSE](LICENSE). Vendored third-party material retains its own license and is listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). Contributions follow [CONTRIBUTING.md](CONTRIBUTING.md).

Copyright (C) 2026 Open-Equilibrium.
