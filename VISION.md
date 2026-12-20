# Vision

## Thesis

AI-agent work should be **structured, observable, measurable and safely reversible**. Watershed is one **AGPL/free-software AI-native work platform** with two independently useful layers:

```text
Control layer:           Meta-Harness
Workspace/action layer:  Liquid
```

```text
Meta-Harness makes agent work durable, observable and orchestrated across harnesses and devices.
Liquid makes human and agent work visible, composable and reversible.
```

This file owns the integrated platform model. Per-product internals live in the V-Specs; canonical terms live in `GLOSSARY.md`.

## Independent products, compound value

- **Meta-Harness:** *Orchestrate, observe and measure agents of any harness, durably across agent hosts.*
- **Liquid:** *Let humans and agents build and safely co-edit a local-first workspace.*

Meta-Harness works without Liquid. Together they add normalized sessions, permissioned agent actions, cross-device workspace access and reversible human/agent collaboration.

Watershed is AGPL/free software: users can inspect, run, self-host, fork and verify its behavior. This is a public-good and community-trust posture, not an open-core monetization model.

## Integration and ownership

Watershed is a monorepo, **not** a monolith. The products own separate state and separate processes: Liquid reaches the Meta-Harness service as a client (ADR-0215).

- **Meta-Harness** is a headless, host-scoped controller. It starts and controls only CLI agents on its own host, while authenticated clients and other agent hosts may reach its public API remotely, and it leaves each harness's behavior and governance unchanged (ADR-0252). Each instance materializes the agent configurations Liquid stores and edits (ADR-0225, ADR-0227) and owns its sessions, transcripts, agent schedules and AgentPulse metrics.
- **Liquid** is a local-first workspace and app-building product. Every interactive client reads and writes its local replica. A central Sync Server coordinates replicas; an optional headless replica, on a server or a separate agent host, lets Automations, schedules and agents there use the same workspace action boundary while user devices are offline.

Liquid is the only Watershed UI that controls agents. It projects one or more Meta-Harness instances into one experience while retaining each record's agent host, owner, freshness and command destination. A friendly agent host and session name hide infrastructure detail without inventing one global controller.

### Workspace sync plane

```mermaid
flowchart LR
  LR["Laptop, phone and headless replicas"] <--> SS["Central Sync Server"]
```

### Live agent-control plane

```mermaid
flowchart TD
  UI["Liquid or BYOA control client"] <--> MH["Owning Meta-Harness instance"]
  MH --> OA["CLI agent processes on the same host"]
```

The Sync Server and a headless replica are separate logical roles, though one hosted deployment may co-locate them. In the M3 MVP, each authorized device holds the whole Workspace, so Roles do not hide content from its owner ([Liquid V-Spec](docs/concept/V-Spec_Liquid.html#sync)). Stable resource identity and versioned sync keep selective replication possible in a later protocol. A headless replica receives a Workspace only after workspace-level opt-in because it adds a separate execution boundary.

### Topology and ownership invariants

- Agent-process ownership is host-local: a Meta-Harness may start, stop and observe only CLI processes on its own host.
- API reachability is independent of execution locality: Liquid or BYOA may call a Meta-Harness from another device when authenticated transport exists.
- Liquid routes every live command to the Meta-Harness instance that owns the addressed session or configuration. A merged projection never creates cross-instance authority.
- Agents use Liquid through the Workspace CLI/API and effective Roles. No visibility, View placement, Connection or Meta-Harness reachability grants implicit Workspace authority.

Workspace sync and live agent control are separate planes. Offline replicas keep working locally. Cached agent state is visibly stale and cannot imply that a live command succeeded.

## Liquid integration boundary

Liquid's Page/Block/View UX, Workspace object lifecycle, Roles, logic levels, App and Block SDKs, and MCP model are canonical in the [Liquid V-Spec](docs/concept/V-Spec_Liquid.html), [glossary](GLOSSARY.md) and [security model](SECURITY.md).

Cross-product implications:

- Meta-Harness never mutates Liquid storage directly; they use the Workspace CLI/API.
- App actions and Workspace mutations remain Liquid-owned, permissioned and recorded in History.
- Meta-Harness agent schedules may invoke Liquid actions only through that boundary; Liquid Automations may invoke authorized Meta-Harness actions through its public API.

## Integrated agent flow

1. A user or developer selects an agent harness, that adapter's configuration and a friendly agent host in Liquid. Each harness uses its documented selection model.
2. Liquid calls the Meta-Harness that owns that agent host; a Meta-Harness schedule or event trigger may start the same run.
3. Meta-Harness starts and supervises the agent process on its host.
4. Liquid shows connection state, progress, transcript and a prompt/steering surface.
5. The run uses its Role to propose or execute permitted project actions and Liquid actions. Every Liquid mutation crosses the permissioned mutation pipeline and enters History.
6. The user may supervise, approve, steer or add follow-up prompts.
7. Meta-Harness retains execution records; Liquid retains its workspace History and cached projections.

Agents never receive authority merely because a Block is visible. They act through the Liquid CLI/API under the effective intersection of Role, session, App and provider capabilities.

## Positioning and non-goals

Position Watershed as a neutral host-scoped control plane + a safe local-first workspace. Do not position it as another generic coding agent, a Notion clone, two unrelated products or a proprietary/open-core service.

- Liquid is an OS-abstracting app, not an operating system.
- Watershed implements no project-code VCS of its own; agent projects remain normal Git repositories, which Liquid's Git integration operates through Meta-Harness (ADR-0190). Liquid History covers only Liquid workspace data.
- Meta-Harness does not control processes on another host.
- The Sync Server does not execute App Blocks or agent commands.
- Liquid does not bypass Meta-Harness to manage CLI agents.
