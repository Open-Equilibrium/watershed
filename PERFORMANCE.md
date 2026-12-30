# Performance

## Review convention

Review each product change across callers and consumers. Bound work and retained state, scale with useful input and simplify before tuning. Check for repeated parsing, scanning, copying, polling, process starts, contention, blocking, global serialization and cancellation leaks. Prefer streaming, incremental work, narrow transfers, bounded queues and explicit ownership. Preserve isolation, cleanup and hard security, correctness, capacity, liveness and durability bounds, including deadlines, protocol limits and checked arithmetic.

## Evidence convention

Document each fixed workload, environment, exact inputs, exclusions, raw observations and useful aggregates (p50, p95, maximum, RSS growth). Once `main` holds the raw observations, a record may name that commit instead of keeping them. Compare like runs without subtracting estimated costs. Keep all workload definitions and only the latest comparable result per workload plus the result before a workload change. Remove decided spikes with their evidence.

Investigate material regressions. If no maintainable fix is clear, keep evidence and record the trade-off through the [decision flow](AGENTS.md#decision-flow). CI may reject invalid workloads, lifecycle, schema, measurements, incomplete reports or missing artifacts. Timeouts guard deadlocks. Timing, throughput and RSS changes never block builds or releases. A binding SLO requires maintainer approval of a measured user need, reference environment, stable workload and enforcement method.

## Meta-Harness

Add fixed observations for each meaningful new cost. Keep local control immediate, configuration incremental, normalization bounded and AgentPulse work proportional to active sessions. T3 runs checkpoints off Liquid's UI path.

## Liquid

Shard Workspaces and filter subscriptions by scope. Load opened Page documents and blobs on demand. Avoid global recomputation across rendering, mutations, History, queries, sync and Apps. Observe encryption, signing and Role checks per synced change. Making the same change again must not cost more each time: [same_change](liquid/liquid-core/tests/same_change/main.rs) checks this for every kind of change, by memory asked for, not by time.

Target next-frame typing independent of Rust, disk or network and build only viewport Views ([architecture](docs/concept/liquid-client-architecture.md)). Measure long-Page input to presented frame, many-View scrolling, large Table paging, sync bursts and memory returned on close across [targets](PLATFORMS.md), including Wayland and Android. A formula at its [limits](SECURITY.md#files-and-exports) builds within 50 ms on the reference Mac. Accepted: under load, one frame while scrolling a message of 200 such formulas took 75 ms. Keep [streaming, thread scrolling and formulas](liquid/benchmarks/AGENT_SURFACE_EVIDENCE.md), [core and replica workloads](liquid/benchmarks/WORKSPACE_CORE_EVIDENCE.md), [Source list open and refresh](liquid/benchmarks/REPOSITORY_LIST_EVIDENCE.md) and [scrolling past Light seams](liquid/benchmarks/LIGHT_SEAM_EVIDENCE.md) comparable.

Making the replica smaller works in short steps three quiet seconds after the last write, and a write waits for one step at most. While a backlog of 30,000 Actions drained (588 steps, release build, load average 13 to 22), a step took a median 10 to 12 ms. Between 1 and at least 9 steps per run took over 50 ms, the longest 87 and 165 ms; on an older file 14 of 622 did, the longest 218 ms. That time is the disk, not the processor. It is accepted, as it occurs only while a backlog drains.
