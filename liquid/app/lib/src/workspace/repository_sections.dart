import 'package:flutter/foundation.dart';

import '../agent/pull_request_order.dart';
import '../rust/api/source.dart';
import 'repository_columns.dart';
import 'repository_rows.dart';

const relevance = 'relevance';

typedef ListSection = ({
  String? heading,
  String? count,
  String? part,
  List<RepositoryRow> rows,
});

List<RepositoryRow> _sorted(
  List<RepositoryRow> rows,
  BridgeSourceList kind,
  String sort,
  PullRequestSize size,
) {
  if (sort == relevance || (kind == .branches && sort == 'updated')) {
    return rows;
  }
  final by = kind == .pullRequests ? PullRequestSort.named(sort) : null;
  final order = by == null ? null : pullRequestOrder(by, size);
  final sorted = [...rows];
  mergeSort(
    sorted,
    compare: (a, b) => switch ((a, b)) {
      (PullRequestRow a, PullRequestRow b) when order != null => order(
        a.summary,
        b.summary,
      ),
      _ => compareRows(sort, a, b),
    },
  );
  return sorted;
}

List<ListSection> sectionsOf(
  List<RepositoryRow> rows, {
  required BridgeSourceList kind,
  required String? sort,
  required String? group,
  required PullRequestSize size,
}) {
  final groups = <Object?, List<RepositoryRow>>{
    if (group == 'involvement')
      for (final group in PullRequestGroup.values) group: [],
  };
  for (final row in rows) {
    final at = switch ((group, row)) {
      ('involvement', PullRequestRow(:final summary)) => PullRequestGroup.of(
        summary,
      ),
      ('project', _) => row.target.project,
      _ => null,
    };
    (groups[at] ??= []).add(row);
  }
  groups.removeWhere((_, held) => held.isEmpty);
  final whole = groups.length < 2;
  return [
    if (groups.isEmpty)
      (heading: null, count: null, part: null, rows: const []),
    for (final MapEntry(:key, value: held) in groups.entries)
      (
        heading: whole
            ? null
            : key is PullRequestGroup
            ? key.label
            : projectNameOf(held.first),
        count: whole ? null : '${held.length}',
        part: null,
        rows: _sorted(held, kind, sort ?? 'updated', size),
      ),
  ];
}
