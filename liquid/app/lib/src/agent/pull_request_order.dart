import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/third_party/meta_harness_core.dart';
import '../session/backend.dart';

enum PullRequestSort(final String label) {
  ready('Merge readiness'),
  blocked('Blocked on me'),
  updated('Recently updated'),
  newest('Newest shown'),
  oldest('Oldest shown'),
  largest('Largest shown'),
  smallest('Smallest shown');

  bool get measures => this == ready || this == largest || this == smallest;

  static PullRequestSort? named(String? name) =>
      values.where((sort) => sort.name == name).firstOrNull;
}

enum PullRequestGroup(final String label) {
  authored('Authored'),
  reviewRequested('Review requested'),
  others('Others');

  static PullRequestGroup of(PullRequestSummary pull) => pull.authored == true
      ? authored
      : pull.reviewRequested == true
      ? reviewRequested
      : others;
}

typedef PullRequestSize = int? Function(PullRequestSummary pull);

int mergeReadiness(PullRequestSummary pull) {
  if (pull.conflicting == true) return 4;
  if (pull.state != 'open') return 3;
  if (pull.draft) return 2;
  if (pull.checksState != 'passing') return 2;
  return pull.reviewDecision == 'approved' ? 0 : 1;
}

int authorPriority(PullRequestSummary pull) {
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

int _recency(PullRequestSummary a, PullRequestSummary b) =>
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

List<PullRequestSummary> sortPullRequests(
  List<PullRequestSummary> pulls,
  PullRequestSort sort, {
  required PullRequestSize size,
  PullRequestGroup group = .others,
}) {
  int Function(PullRequestSummary, PullRequestSummary) tiered(
    int Function(PullRequestSummary pull) tier,
  ) =>
      (a, b) => _first([tier(a).compareTo(tier(b)), _recency(a, b)]);
  int measured(
    PullRequestSummary a,
    PullRequestSummary b,
    int? Function(PullRequestSummary pull) of,
    int sign,
  ) => _first([
    _knownFirst(of(a), of(b), (a, b) => sign * a.compareTo(b)),
    _recency(a, b),
  ]);
  int? created(PullRequestSummary pull) => _time(pull.created);
  final compare = switch (sort) {
    .ready => (PullRequestSummary a, PullRequestSummary b) => _first([
      mergeReadiness(a).compareTo(mergeReadiness(b)),
      measured(a, b, size, 1),
    ]),
    .blocked => switch (group) {
      .authored => tiered(authorPriority),
      .reviewRequested => tiered((pull) => pull.state == 'open' ? 0 : 1),
      .others => null,
    },
    .updated => null,
    .newest => (a, b) => measured(a, b, created, -1),
    .oldest => (a, b) => measured(a, b, created, 1),
    .largest => (a, b) => measured(a, b, size, -1),
    .smallest => (a, b) => measured(a, b, size, 1),
  };
  if (compare == null) return pulls;
  final sorted = [...pulls];
  mergeSort(sorted, compare: compare);
  return sorted;
}

Map<PullRequestGroup, List<PullRequestSummary>> groupPullRequests(
  List<PullRequestSummary> pulls,
) {
  final groups = <PullRequestGroup, List<PullRequestSummary>>{};
  for (final pull in pulls) {
    (groups[PullRequestGroup.of(pull)] ??= []).add(pull);
  }
  return {for (final group in PullRequestGroup.values) group: ?groups[group]};
}

typedef _Measured = ({String updated, LineCount? lines});

class PullRequestSizes() extends ChangeNotifier {
  final _measured = <String, _Measured>{};
  bool _disposed = false;

  LineCount? linesOf(PullRequestSummary pull) =>
      pull.lines ?? _measured[pull.url]?.lines;

  int? of(PullRequestSummary pull) => switch (linesOf(pull)) {
    final lines? => lines.added + lines.removed,
    null => null,
  };

  Future<void> read(
    GitBackend git,
    List<PullRequestSummary> pulls, {
    String? project,
  }) async {
    final asked = <PullRequestSummary, PullRequestAt>{
      for (final pull in pulls)
        if (pull.lines == null && _measured[pull.url]?.updated != pull.updated)
          if (pull.project ?? project case final project?)
            pull: PullRequestAt(
              project: project,
              repository: pull.repository,
              number: pull.number,
            ),
    };
    if (asked.isEmpty) return;
    for (final pull in asked.keys) {
      _measured[pull.url] = (updated: pull.updated, lines: linesOf(pull));
    }
    final List<LineCount?> read;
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
