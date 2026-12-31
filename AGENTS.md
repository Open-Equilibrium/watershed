# AGENTS.md

These rules apply to every file an agent creates or edits, including this one.

## Documentation policy

1. **Minimal and simple** — the least text that fully conveys the point, one clear structure per file; prune what is outdated on edit. Human review is the bottleneck.
2. **One canonical home** — each topic lives in exactly one file, named in the `README.md` topic index (add a row before writing about a new topic); elsewhere link to it, never duplicate. Structure docs so the smallest relevant file answers.
3. **One name per concept** — define each term once in `GLOSSARY.md` before use; no synonyms; qualify overloaded words such as "sandbox" or "host".
4. **Status by file** — `SECURITY.md` holds implemented guarantees and accepted risks only, `PLAN.md` open work only, V-Specs the target; run and review history stays in Git, CI and GitHub issues.
5. **Mockups until built** — a mockup (using `docs/design/tokens.css`) specifies unbuilt UI; the PR that ships its slice moves its remaining decisions into the ADR log or `docs/design/guidelines.md` and deletes it.
6. **Benchmark text cuts** — a change that shrinks agent-facing text (this file, skills, docs agents read) merges only after an A/B agent-effectiveness benchmark (old vs new tree, real agents, repeated runs) shows no measurable drop.

The visual V-Specs under `docs/concept/` favor information quality and implementation clarity over token efficiency: keep them accurate, navigable and self-contained, referencing canonical policy instead of copying it.

## Hard rules (non-negotiable)

1. **English only** in code, comments, docs and identifiers.
2. **Never assume.** Ask the maintainer or record an open decision ([Decision flow](#decision-flow)); never fill a gap with a guess.
3. **Never decide for the maintainer.** Architecture, product, naming, dependency, licensing and design choices are the maintainer's unless the maintainer has explicitly decided them in the current task. The agent that coordinates the work for the maintainer decides alone while vision and architecture stay the same and the risk is low. ADRs always need prior approval.
4. **Blocked = stop and report.** In autonomous runs, do not work around a blocking question: stop and return the exact decisions needed, with realistic options, pros/cons and a recommendation.
5. **No secrets.** Never read, print or commit credentials, tokens, keys, cookies or `.env` files; name CI secrets only.
6. **Watershed tests are sacred.** Write a failing test before new Watershed behavior; never weaken, skip, delete or lower coverage thresholds to make a run pass. Tests are meaningful, behavior-focused and proportionate, per `TESTING.md`; implementation-symptom tests do not count.
7. **Durable artifacts over chat.** Record decisions and state in files; human review is the final gate.
8. **Concurrency awareness.** Other agents may be active in Liquid or Meta-Harness at any time: coordinate through branches, PRs and the decision flow, never assume exclusive ownership of files or branches, and merge parallel changes cleanly.
9. **MVP VCS boundary.** Build no Watershed-owned project-code VCS engine or project history; Liquid's action history over its own data stays in scope. Git on agent projects, with its per-turn checkpoints, is T3 Code's: Meta-Harness runs it and Liquid presents it ([SECURITY.md](SECURITY.md#mvp-vcs-boundary), ADR-0011, ADR-0282).

## Decision flow

Open milestone-relevant question → `docs/decisions/open-decisions.html` → maintainer decides → terse entry in `docs/adr/ADR-LOG.md`.

- **open-decisions.html** is for the human: live decisions only, explained for a reader who is not an expert in the area, with realistic options, pros/cons and a recommendation. It stays valid, self-contained HTML that renders after every change.
- **ADR-LOG.md** is for agents: decided items only, each entry at most ~600 characters (decision, why, links); details live in the canonical doc, and no proposal file outlives its decision.
- **Hygiene:** keep active ADR entries plus live open decisions under 100 and consolidate before 80; obvious, superseded or purely operational history belongs in the canonical docs.

## Conventions

- **Audience:** Agentic Engineers configure agents and their capability boundaries; others use those agents without making security decisions. Keep configuration an informed choice and use simple; responsibility follows the configuration. This never weakens fail-closed invariants, secret handling, explicit destructive actions or required approvals.
- **Platforms:** follow `PLATFORMS.md`; judge a shared dependency by its actual consumers, Liquid included, not by a workspace-wide support promise.
- **GUI:** every change starts with HTML mockups the maintainer approves before implementation, consistent with [the design guidelines](docs/design/guidelines.md) and their tokens.
- **Less is more:** prefer deletion and consolidation; every new line is the smallest evidence-backed way to keep required behavior, without duplicating code, tests, docs or abstractions. Keep modules cohesive, boundaries narrow and responsibilities explicit; reuse only when it reduces duplication and maintenance cost, and add no abstraction that does not make change simpler. Treat unusually large files as mandatory audit signals and split them along independent reasons to change.
- **Prompt before code:** before building a function, try the wish as a prompt to an agent with the existing tools, three runs. Only what fails, or must be certain (data, permissions, Undo, privacy, everyday use, use without an agent), becomes code; challenge existing rare functions the same way.
- **Performance** is a design KPI per `PERFORMANCE.md`.
- **Changes:** small, scoped commits on short-lived topic branches from `main`, which is PR-only ([git skill](.agents/skills/git/SKILL.md), [CONTRIBUTING.md](CONTRIBUTING.md)). One Goal/PR covers one risk boundary; mechanical renames stay apart from behavior changes.
- **Dependency changes:** a PR that adds a dependency or moves a pin runs the [supply-chain check](SECURITY.md#supply-chain) and states its result in the PR.
- **Definition of Done:** code, tests and coverage per `TESTING.md`, green CI, updated docs, and a `GLOSSARY.md` entry for every new term. Only speed changes need their own measurements. Run the release performance check in `PERFORMANCE.md` before each release.
- **Repository agent setup:** `AGENTS.md`, `.codex/**` and `.agents/**` are maintainer-owned inputs that only Codex CLI parses and loads, not Watershed surfaces. They are outside Watershed tests, coverage, performance, KPIs, release promises, the Definition of Done and every closeout review, Autoreview and Clawpatch included; a change limited to them triggers none of those gates. Keep automated checks of it optional and sparse; build no parallel validator. Instead, the consuming agent verifies in its live session that required instructions, skills, MCPs and tools loaded and work and that it followed these conventions, and reports setup failures directly.

## Session workflow

For Watershed changes only. Role names are task mandates for the `worker` subagent.

1. Orient through `repo_mapper` and `docs_scout` when delegation is allowed.
2. For code changes, write the failing behavior test, make the smallest green fix, refactor only while green.
3. Close out through the [closeout skill](.agents/skills/closeout/SKILL.md): gate, reviews, PR and `doc_sync`.

In Claude Code, never wait in the foreground: start every command that waits for something (a job, CI, another agent), a polling loop too, with `run_in_background: true`. It wakes you when it ends, as a sub-agent too.

Silence alone does not make a subagent stale: message it first. An editing subagent silent for 30 minutes with no new commits is stale; close it and continue from the latest branch state.

## Codex setup

- **Skills** in `.agents/skills/`: `git` (Git mechanics), `closeout` (ordered PR closeout), `autoreview` (structured review), `clawpatch` (runtime package review).
- **Subagent:** use only `worker`; [.codex/agents/worker.toml](.codex/agents/worker.toml) is canonical for its model, reasoning effort, service tier and role mandates, which callers never override. Never select the `ultrafast` service tier; Autoreview and Clawpatch inherit the project config's tier. Each task prompt gives role, scope, ownership, edit or read-only authority and expected evidence.
- **Hooks** in `.codex/hooks/` are advisory guardrails, not security boundaries.
- Every agent `developer_instructions` value and every skill body starts with the exact standalone line `Obey AGENTS.md.` (first instructions line; first body line after front matter). It is authoritative; later content may add scope but never weaken it.
