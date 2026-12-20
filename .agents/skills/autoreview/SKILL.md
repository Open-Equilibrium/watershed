---
name: autoreview
description: "Run a structured code review after a green gate and before clawpatch/PR."
---

Obey AGENTS.md.

# Autoreview

Closeout code review through the bundled helper (not Guardian `auto_review` routing), which bundles the diff without repository agent setup, calls one engine read-only with tools and web search, validates one structured result, prints `autoreview clean: no accepted/actionable findings reported` on success and exits nonzero on findings.

## Run

```bash
AUTOREVIEW=.agents/skills/autoreview/scripts/autoreview  # Windows: python .agents\skills\autoreview\scripts\autoreview
"$AUTOREVIEW" --engine codex --model "codex=$AUTOREVIEW_MODEL" --thinking "codex=$AUTOREVIEW_THINKING" --mode branch --base origin/main
```

- Set `AUTOREVIEW_MODEL` and `AUTOREVIEW_THINKING` from `model` and `model_reasoning_effort` in [.codex/agents/worker.toml](../../../.codex/agents/worker.toml); pass these engine flags on every run. Never switch engine or model; on capacity errors retry the same command.
- Target: `--mode branch --base origin/<PR base>` for branch or PR work, `--mode commit --commit <ref>` for landed work, `--mode local` only for an uncommitted patch. `auto` picks dirty work, then the PR base, then `origin/main`.
- Format first, then `--parallel-tests "<focused test command>"` may run tests alongside (`--parallel-tests-shell powershell|pwsh` for PowerShell commands). If tests or review lead to edits, rerun both.
- `--help` lists options such as `--prompt-file`, `--dataset`, `--stream-engine-output`. Panels (`--panel`, `--reviewers codex,claude`) only when requested or risk justifies the spend.
- A run can take 30 minutes. `review still running: … elapsed=… pid=…` lines are progress; inspect the process only after several missed heartbeats, 30 minutes or a failed subprocess.

## Findings

- Treat findings as advisory: re-derive them from the diff and verify against real code paths, adjacent tests, cross-references, downstream effects and, where relevant, dependency docs or source. Refute speculative ones with evidence.
- Reject unrealistic edge cases, speculative risks and broad rewrites. Report security only for a concrete, actionable risk or a removed safety check. Suppressed security findings stay auditable: kept in structured output, with an unsuppressible notice in active output, and no aggregate hiding unrelated active risk.
- For a real finding, inspect its siblings in scope and fix the bug class at once where practical, with small red/green fixes at the right ownership boundary; stop at touched surfaces, owner boundaries and follow-up territory. Rerun affected checks.
- Regression provenance keeps roles apart (blamed code author, blamed PR author, merger, current PR author, PR and date), else cites the blamed commit's SHA, date and author; never guess a merger.
- Repeat until a run exits 0 with no accepted/actionable finding, or the closeout skill's open search-space stop triggers. Then stop: no extra run for nicer wording.

## Report

The review command, tests run, findings accepted or rejected with brief reasons, and the final clean run (or why a remaining finding was consciously rejected).
