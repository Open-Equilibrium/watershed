import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/git.dart';
import '../session/backend.dart';

enum PullRequestSort {
  ready('Merge readiness'),
  blocked('Blocked on me'),
  updated('Recently updated'),
  newest('Newest shown'),
  oldest('Oldest shown'),
  largest('Largest shown'),
  smallest('Smallest shown');

  const PullRequestSort(this.label);
  final String label;

  bool get measures => this == ready || this == largest || this == smallest;

  static PullRequestSort? named(String? name) =>
      values.where((sort) => sort.name == name).firstOrNull;
}

enum PullRequestGroup {
  authored('Authored'),
  reviewRequested('Review requested'),
  others('Others');

  const PullRequestGroup(this.label);
  final String label;

  static PullRequestGroup of(BridgePullRequestSummary pull) =>
      pull.authored == true
      ? authored
      : pull.reviewRequested == true
      ? reviewRequested
      : others;
}

typedef PullRequestSize = int? Function(BridgePullRequestSummary pull);

int mergeReadiness(BridgePullRequestSummary pull) {
  if (pull.conflicting == true) return 4;
  if (pull.state != 'open') return 3;
  if (pull.draft) return 2;
  if (pull.checksState != 'passing') return 2;
  return pull.reviewDecision == 'approved' ? 0 : 1;
}

int authorPriority(BridgePullRequestSummary pull) {
  if (pull.state != 'open') return 6;
  if (pull.conflicting == true) return 0;
  if (pull.reviewDecision == 'changes-requested') return 1;
  if (pull.checksState == 'failing') return 2;
  if (pull.draft) return 3;
  return pull.checksState == 'passing' && pull.reviewDecision == 'approved'
      ? 5
      : 4;
}

int? _time(String? at) =>
    at == null ? null : DateTime.tryParse(at)?.millisecondsSinceEpoch;

int _recency(BridgePullRequestSummary a, BridgePullRequestSummary b) =>
    (_time(b.updated) ?? _time(b.created) ?? 0).compareTo(
      _time(a.updated) ?? _time(a.created) ?? 0,
    );

int _knownFirst(int? a, int? b, int Function(int a, int b) compare) =>
    switch ((a, b)) {
      (final a?, final b?) => compare(a, b),
      (null, null) => 0,
      (null, _) => 1,
      (_, null) => -1,
    };

int _first(Iterable<int> comparisons) =>
    comparisons.firstWhere((compared) => compared != 0, orElse: () => 0);

List<BridgePullRequestSummary> sortPullRequests(
  List<BridgePullRequestSummary> pulls,
  PullRequestSort sort, {
  required PullRequestSize size,
  PullRequestGroup group = PullRequestGroup.others,
}) {
  int Function(BridgePullRequestSummary, BridgePullRequestSummary) tiered(
    int Function(BridgePullRequestSummary pull) tier,
  ) =>
      (a, b) => _first([tier(a).compareTo(tier(b)), _recency(a, b)]);
  int dated(BridgePullRequestSummary a, BridgePullRequestSummary b, int sign) =>
      _first([
        _knownFirst(
          _time(a.created),
          _time(b.created),
          (a, b) => sign * a.compareTo(b),
        ),
        _recency(a, b),
      ]);
  int sized(BridgePullRequestSummary a, BridgePullRequestSummary b, int sign) =>
      _first([
        _knownFirst(size(a), size(b), (a, b) => sign * a.compareTo(b)),
        _recency(a, b),
      ]);
  final compare = switch (sort) {
    PullRequestSort.ready =>
      (BridgePullRequestSummary a, BridgePullRequestSummary b) => _first([
        mergeReadiness(a).compareTo(mergeReadiness(b)),
        sized(a, b, 1),
      ]),
    PullRequestSort.blocked => switch (group) {
      PullRequestGroup.authored => tiered(authorPriority),
      PullRequestGroup.reviewRequested => tiered(
        (pull) => pull.state == 'open' ? 0 : 1,
      ),
      PullRequestGroup.others => null,
    },
    PullRequestSort.updated => null,
    PullRequestSort.newest => (a, b) => dated(a, b, -1),
    PullRequestSort.oldest => (a, b) => dated(a, b, 1),
    PullRequestSort.largest => (a, b) => sized(a, b, -1),
    PullRequestSort.smallest => (a, b) => sized(a, b, 1),
  };
  if (compare == null) return pulls;
  final sorted = [...pulls];
  mergeSort(sorted, compare: compare);
  return sorted;
}

Map<PullRequestGroup, List<BridgePullRequestSummary>> groupPullRequests(
  List<BridgePullRequestSummary> pulls,
) {
  final groups = <PullRequestGroup, List<BridgePullRequestSummary>>{};
  for (final pull in pulls) {
    (groups[PullRequestGroup.of(pull)] ??= []).add(pull);
  }
  return {for (final group in PullRequestGroup.values) group: ?groups[group]};
}

typedef _Measured = ({String updated, BridgeLineCount? lines});

class PullRequestSizes extends ChangeNotifier {
  final _measured = <String, _Measured>{};
  bool _disposed = false;

  BridgeLineCount? linesOf(BridgePullRequestSummary pull) =>
      pull.lines ?? _measured[pull.url]?.lines;

  int? of(BridgePullRequestSummary pull) => switch (linesOf(pull)) {
    final lines? => lines.added + lines.removed,
    null => null,
  };

  Future<void> read(
    GitBackend git,
    List<BridgePullRequestSummary> pulls, {
    String? project,
  }) async {
    final asked = <BridgePullRequestSummary, BridgePullRequestAt>{
      for (final pull in pulls)
        if (pull.lines == null && _measured[pull.url]?.updated != pull.updated)
          if ((pull.project ?? project, pull.repository) case (
            final project?,
            final repository?,
          ))
            pull: BridgePullRequestAt(
              project: project,
              repository: repository,
              number: pull.number,
            ),
    };
    if (asked.isEmpty) return;
    for (final pull in asked.keys) {
      _measured[pull.url] = (updated: pull.updated, lines: linesOf(pull));
    }
    final List<BridgeLineCount?> read;
    try {
      read = await git.pullRequestSizes([...asked.values]);
    } on Object {
      asked.keys.map((pull) => pull.url).forEach(_measured.remove);
      return;
    }
    if (_disposed) return;
    for (final (index, pull) in asked.keys.indexed) {
      if (read.elementAtOrNull(index) case final lines?) {
        _measured[pull.url] = (updated: pull.updated, lines: lines);
      }
    }
    notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }
}
