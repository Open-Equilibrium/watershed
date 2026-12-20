---
name: clawpatch
description: "Final runtime package review gate after autoreview and before PR."
---

Obey AGENTS.md.

# Clawpatch

Run in the project root without interleaving unrelated commands. Every model-invoking `review` or `revalidate` takes `--provider codex --model <model> --reasoning-effort <model_reasoning_effort>` with the values from [.codex/agents/worker.toml](../../../.codex/agents/worker.toml).

1. Once per checkout: `pnpm install`, `pnpm exec clawpatch doctor`. First run per repo: `pnpm exec clawpatch init`, then `map`; rerun `map` after structural changes.
2. `pnpm exec clawpatch review --limit <number of features> --jobs 4`, then `report`.
3. Take findings one at a time (`next`, `show --finding <id>`). They are advisory: verify each against real code paths, adjacent tests, cross-references and downstream effects. Triage a false positive with `triage --finding <id> --status false-positive --note "<real reason>"`; fix a real one red/green, then `revalidate --finding <id>`.
4. Commit stable states (`git` skill).
5. Repeat until `pnpm exec clawpatch revalidate --all --status open` leaves no open actionable finding, or the closeout skill's open search-space stop triggers: then report `BLOCKED` and stop.

- Repository agent setup is out of scope: never map, review, triage or revalidate it.
- Never hand-edit `.clawpatch/` or weaken tests.
- If a finding implies an undecided architectural or product question, stop and record it through the decision flow instead of guessing a fix.
