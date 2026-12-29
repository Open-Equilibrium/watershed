# Contributing

Follow the [Code of Conduct](CODE_OF_CONDUCT.md) and [repository rules](AGENTS.md). Contributions use the [project license](README.md#license) (`AGPL-3.0-only` in metadata and docs). No CLA is required.

1. Pick or open an issue. Raise decisions through the [decision flow](AGENTS.md#decision-flow) first.
2. Keep commits scoped and sign off with `git commit -s`. The final PR body becomes the squash message and must include `Signed-off-by: Name <email>` for every contributor under the [DCO](https://developercertificate.org/). DCO checks must pass. Dependabot PRs are exempt from trailers.
3. Follow [testing](TESTING.md) and [performance](PERFORMANCE.md) requirements. Code, including embedded scripts and heredocs, has no comments or docstrings except generated files and shebangs. The [check](tests/test_no_code_comments.py) cannot inspect embedded scripts.
4. Reference the issue or decision in the PR.
5. If GitHub cancels a Mac job because no machine was free, the maintainer may merge once [`mac-check`](TESTING.md#ci) has passed that job for the same merged tree and everything else is green on GitHub; the pull request says so. Finished pull requests may share one check of a tree that contains them all: then they are merged directly after one another, and main must end as exactly that tree. Changes to security, stored data or installation are checked alone. A job that failed is never replaced, and neither is one of a pull request from a fork, because `mac-check` runs its code with your account.

## Merging

The maintainer merges, or the agent that coordinates the work for the maintainer. That agent merges only after a clean review by someone who did not write the change, with green CI and passing DCO, and may then use the maintainer's admin rights in place of the second approval GitHub requires, never past CI or DCO. Subagents never merge.
