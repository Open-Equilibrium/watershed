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

Liquid crates and their responsibilities: [liquid/README.md](../liquid/README.md#layout).

Meta-Harness crates: `meta-harness-core` holds the service and its API, the client that `meta` and Liquid use, remote access and host links, the central configuration, the pinned T3 Code server and its client protocol, and the host, thread and Git model. `meta-harness-cli` is `meta`: the service, configuration, remote access, host links and the login service.
