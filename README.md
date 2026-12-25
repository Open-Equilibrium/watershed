# Watershed

Watershed is a free software platform for measurable, reversible agent work. [Meta-Harness](meta-harness/README.md) runs CLI agents on their hosts. [Liquid](liquid/README.md#run) is a local-first workspace for people and agents. Both are in development. [Flow Agent](https://github.com/Open-Equilibrium/flow-agent) is a separate project.

## Build and test

From the repository root, build with `cargo build --locked --workspace`. See [test prerequisites and isolated execution](TESTING.md#development-toolchain) before running tests.

## Topic index

| Topic | Canonical home |
|---|---|
| Products and readiness | [Vision](VISION.md), [open work](PLAN.md), [native targets](PLATFORMS.md) |
| Vocabulary and dependencies | [Glossary](GLOSSARY.md), [crate map and module boundaries](docs/architecture.md) |
| Meta-Harness | [Install](meta-harness/README.md#install), [service, API and CLI](docs/concept/V-Spec_MetaHarness.html#surfaces), [providers](docs/concept/V-Spec_MetaHarness.html#t3-stack) |
| Releases and updates | [Target](docs/concept/V-Spec_MetaHarness.html#updates), [download trust](SECURITY.md#download-trust) |
| Agent configuration | [Host](docs/concept/V-Spec_MetaHarness.html#config), [Liquid editor](docs/concept/V-Spec_Liquid.html#permissions) |
| Remote access and host links | [Pairing commands](meta-harness/README.md#remote-access-and-host-links), [orchestration](docs/concept/V-Spec_MetaHarness.html#orchestration), [service trust](SECURITY.md#meta-harness-service-and-configuration) |
| Sessions | [Governance](SECURITY.md#meta-harness-agent-sessions), [host moves](docs/concept/V-Spec_MetaHarness.html#host-move), [durability](docs/concept/V-Spec_MetaHarness.html#durability), [record export](docs/concept/V-Spec_MetaHarness.html#boundary) |
| Project Git and checkpoints | [MVP boundary](SECURITY.md#mvp-vcs-boundary), [target](docs/concept/V-Spec_MetaHarness.html#git-integration) |
| Liquid | [Client architecture](docs/concept/liquid-client-architecture.md), [Pages, Blocks and Tables](docs/concept/V-Spec_Liquid.html#model), [Markdown](docs/concept/V-Spec_Liquid.html#markdown), [Repository Sources](docs/concept/V-Spec_Liquid.html#repository-sources) |
| Replica topology | [Sync, areas, agent hosts and headless replicas](docs/concept/V-Spec_Liquid.html#sync) |
| Workspace access | [Role enforcement](SECURITY.md#liquid-workspace-access--external-agent-edits), [grants](docs/concept/V-Spec_Liquid.html#agent-grants), [History and CLI/API](docs/concept/V-Spec_Liquid.html#history) |
| Liquid agents | [Workspace channel](docs/concept/liquid-client-architecture.md#workspace-channel), [skills, liq link and built-in thread](docs/concept/liquid-client-architecture.md#agent-skills-and-the-built-in-thread) |
| Private texts | [Encryption, key and limits](SECURITY.md#private-texts) |
| Apps and extensions | [SDKs, App CSS and MCP](docs/concept/V-Spec_Liquid.html#apps), [writing Apps](liquid/liquid-app-runtime/AUTHORING.md), [build and runtime](docs/concept/liquid-client-architecture.md#app-code), [confinement](SECURITY.md#liquid-app-runtime) |
| Local model | [Filling in fields](docs/concept/V-Spec_Liquid.html#logic), [process, model file and risks](SECURITY.md#local-model) |
| WebKit | [Browser tab](SECURITY.md#liquid-browser-tab), [HTML renders](SECURITY.md#liquid-html-renders) |
| Verification | [Tests and CI](TESTING.md#ci), [performance evidence](PERFORMANCE.md#evidence-convention), [dependency updates and monthly audit](SECURITY.md#supply-chain) |
| Contributions | [Contributing](CONTRIBUTING.md), [repository rules](AGENTS.md), [Dart syntax](liquid/README.md#dart-syntax), [design and tokens](docs/design/guidelines.md) |
| Decisions | [Open](docs/decisions/open-decisions.html), [accepted](docs/adr/ADR-LOG.md) |
| License | [Terms](#license), [third-party notices](THIRD_PARTY_NOTICES.md) |

## License

Copyright (C) 2026 Open-Equilibrium. Unless otherwise stated, Watershed-authored files use the [GNU Affero General Public License, version 3 only](LICENSE) (`AGPL-3.0-only`). Third-party material retains its own licenses.
