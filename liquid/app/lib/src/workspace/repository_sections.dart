import '../rust/third_party/meta_harness_core.dart';
import '../agent/pull_request_order.dart';
import '../rust/api/git.dart';
import '../rust/api/source.dart';
import 'repository_columns.dart';
import 'repository_rows.dart';

typedef ListSection = ({
  String? heading,
  String? count,
  String? part,
  List<RepositoryRow> rows,
});

ListSection _section(String heading, List<RepositoryRow> rows) =>
    (heading: heading, count: '${rows.length}', part: null, rows: rows);

List<RepositoryRow> _sorted(
  List<RepositoryRow> rows,
  BridgeSourceList kind,
  String? sort,
  PullRequestSize size, [
  PullRequestGroup group = .others,
]) {
  if (sort == null || sort == 'created') return rows;
  final by = kind == .pullRequests ? PullRequestSort.named(sort) : null;
  if (by == null) return [...rows]..sort((a, b) => compareRows(sort, a, b));
  final pulls = {
    for (final row in rows)
      if (row is PullRequestRow) row.summary: row,
  };
  return [
    for (final pull in sortPullRequests(
      [...pulls.keys],
      by,
      size: size,
      group: group,
    ))
      pulls[pull]!,
  ];
}

List<ListSection> sectionsOf(
  List<RepositoryRow> rows, {
  required BridgeSourceList kind,
  required String? sort,
  required String? group,
  required PullRequestSize size,
}) {
  if (kind == .pullRequests && (group == 'involvement' || sort == 'blocked')) {
    final pulls = <PullRequestSummary, RepositoryRow>{
      for (final row in rows)
        if (row is PullRequestRow) row.summary: row,
    };
    final sections = [
      for (final MapEntry(key: group, value: held) in groupPullRequests([
        ...pulls.keys,
      ]).entries)
        _section(
          group.label,
          _sorted(
            [for (final pull in held) pulls[pull]!],
            kind,
            sort,
            size,
            group,
          ),
        ),
    ];
    if (group == 'involvement' && sections.length > 1) return sections;
    return [
      _plain([for (final section in sections) ...section.rows]),
    ];
  }
  if (group == 'project') {
    final projects = <String, List<RepositoryRow>>{};
    for (final row in rows) {
      (projects[projectNameOf(row)] ??= []).add(row);
    }
    if (projects.length > 1) {
      return [
        for (final MapEntry(key: name, value: held) in projects.entries)
          _section(name, _sorted(held, kind, sort, size)),
      ];
    }
  }
  return [_plain(_sorted(rows, kind, sort, size))];
}

ListSection _plain(List<RepositoryRow> rows) =>
    (heading: null, count: null, part: null, rows: rows);
