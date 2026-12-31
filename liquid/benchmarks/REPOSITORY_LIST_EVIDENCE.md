# Liquid repository list performance evidence

Observational evidence for the repository Source lists, kept under the [evidence convention](../../PERFORMANCE.md#evidence-convention). No threshold applies.

## Environment

- macOS 27.0 (Darwin 27.0.0), debug JIT.
- Flutter 3.47.9 `flutter test`; a fake agent host, so no GitHub, Meta-Harness or disk latency is included.
- One run, observed on 2026-12-20 on the branch `liquid/gh-s4`.

## Workloads

| Workload | Historical command at `0e68c9c5e9` | Input | Exclusions |
| --- | --- | --- | --- |
| Open and merge a repository list | `flutter test test/repository_list_perf_test.dart` | 50 pull requests through the fake host; open the list, then one refresh that adds one pull request and shows it through the pill | Refreshes over several loaded pages, real network and Meta-Harness reads, Rust, font loading beyond the test host |

## Observations

- Open and render of 50 pull request rows: 613.437 ms.
- Refresh that merges one new row into the shown list: 221.172 ms.

These are one debug-JIT sample on a fake host. They are kept for comparison, not as a budget.

### Raw output

```json
{"workload":"repository list, 50 pull requests","open_and_render_ms":613.437,"refresh_merge_ms":221.172,"rows":51}
```
