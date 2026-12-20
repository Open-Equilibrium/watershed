# Current implementation architecture

This diagram maps the Rust workspace. Product topology is canonical in [`VISION.md`](../VISION.md). Security and evidence remain in [`SECURITY.md`](../SECURITY.md) and [`TESTING.md`](../TESTING.md).

## Rust workspace crates

Arrows mean “depends on.” This graph includes current Cargo workspace members only.

```mermaid
flowchart TD
  MC[meta-harness-cli] --> M[meta-harness-core]
  L[liquid_bridge] --> M
  L --> LS[liquid-storage]
  L --> LC[liquid-core]
  L --> LCH[liquid-channel]
  LC --> LCH
  LS --> LC
  LC --> AR[liquid-app-runtime]
  LCLI[liquid-cli] --> LCH
```

The package manifests are the executable dependency source of truth. Test-only dependencies are omitted.

Liquid crates: `liquid-core` holds the object model, the mutation pipeline with its Role gate for agent actors, thread-bound agent grants, Proposals and History; `liquid-storage` holds the SQLite replica; `liquid_bridge` exposes the Workspace to the Flutter app and serves the Workspace channel; `liquid-channel` is the `liq` wire contract, command list, help and App limits, and `liquid-cli` is `liq`, a thin client of `liquid-channel`; `liquid-app-runtime` confines App code ([SECURITY.md](../SECURITY.md#liquid-app-runtime)).

Meta-Harness crates: `meta-harness-core` holds the service and its API, the client that `meta` and Liquid use, remote access and host links, the central configuration, the pinned T3 Code server and its client protocol, and the host, thread and Git model. `meta-harness-cli` is `meta`: the service, configuration, remote access, host links and the login service.
