---
name: git
description: "Git mechanics for protected-main topic branches, stable commits and squash-ready PRs."
---

Obey AGENTS.md.

# Git

Open a PR only after the `closeout` skill's pre-PR steps. DCO: [CONTRIBUTING.md](../../../CONTRIBUTING.md).

## Text

- Branches `<type>/<scope>-<summary>`, `type` in `feat|fix|docs|test|ci|chore|refactor`, one logical change each.
- Commit subjects and PR titles: imperative, scoped (`runtime: bound run-state ids`), at most 72 characters. Bodies: what and why, issue/decision/ADR references, validation evidence; never batch unrelated changes.
- No AI, agent or tool references in branch names, commits or PR text, and no bot co-author or generated-with trailers. No secrets in Git or GitHub text.

## Branches

- `main` is protected by ruleset `protect-main` (PR-only, green CI, a second approval). If protection is missing, stop; never push to `main`.
- Reuse the current branch when it fits; otherwise fetch `origin`, fast-forward local `main` and branch from it.
- A topic branch never tracks `origin/main`: unset or repoint that upstream. Stay current by merging `origin/main`; never rewrite published history.
- Subagents never create, switch, merge or push branches or open PRs; they may commit stable fixes in their assigned scope.

## Commits

- Commit each stable state unasked once affected checks pass and docs match behavior: `git commit -s` as the configured Git user.
- Later changes go in a new commit. Amend only unpublished commits, and only to correct metadata such as messages or trailers; never rewrite `main`.

## Pull requests

1. Draft `.codex-logs/pr-body.md` per `.github/PULL_REQUEST_TEMPLATE.md`. PRs are squash-merged, so title and body stand alone as the final commit message: what and why, references, validation evidence and `Signed-off-by:` trailers for every contributor.
2. Run `gh auth status`; verify that neither branch nor upstream is `main` or `origin/main` and that main protection exists.
3. `git push -u origin HEAD:refs/heads/<branch>`, then `gh pr create --base main --head <branch> --body-file .codex-logs/pr-body.md`.
4. After `doc_sync`, check `gh pr view --json mergeStateStatus,mergeable,statusCheckRollup,headRefOid,baseRefOid` and `gh pr checks --watch` (plus `--required` when GitHub exposes required checks). Every relevant check must pass, required or not.

If the branch falls behind, merge `origin/main` when clean; stop if that conflicts or needs rewriting published history. Merge only by the [merge rule](../../../CONTRIBUTING.md#merging).
