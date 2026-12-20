# Vision

## Thesis

Watershed is a self-hostable, AGPL platform for observable, measurable and reversible agent work. Its products run independently, own separate state and meet through public APIs.

- **Meta-Harness** orchestrates CLI agents across harnesses and devices. Each headless service owns its host's processes, configuration, schedules, transcripts and metrics. The harness governs execution.
- **Liquid** lets people and agents co-edit a local-first Workspace and build Apps. It owns Workspace permissions and History and is Watershed's sole UI for agent control.

Validate Meta-Harness adoption before promoting Liquid separately. Avoid open-core or monetization framing and a generic Notion clone. Liquid always manages CLI agents through Meta-Harness.

## Topology and ownership invariants

**Live control.** Liquid or a BYOA client addresses the owning Meta-Harness directly over an authenticated connection. The person chooses a host, harness and configuration. Only that host launches and supervises the process. Liquid combines sessions while retaining owner, command destination and freshness. A cached transcript cannot confirm a live command. The person can steer, answer and approve as the session runs. See the [control contract](docs/concept/V-Spec_MetaHarness.html#surfaces) and [Git boundary](SECURITY.md#mvp-vcs-boundary).

**Workspace sync.** Interactive replicas work offline. The central Sync Server exchanges committed changes and executes neither Apps nor agent commands. A co-located headless replica needs explicit Workspace opt-in to act while devices are offline. M3 replicates the whole Workspace to each authorized device. Roles cannot hide data from its owner. See [sync](docs/concept/V-Spec_Liquid.html#sync).

**Cross-product actions.** An Automation can call the Meta-Harness API. Agents and scheduled runs use Liquid's Workspace CLI/API under the intersecting Role, session, App and provider limits. A visible View, Connection or reachable host grants no authority. Only Liquid writes its data and records [Workspace Actions](SECURITY.md#liquid-workspace-access--external-agent-edits).
