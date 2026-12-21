import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/git.dart';
import '../rust/api/github.dart';
import '../rust/api/source.dart';
import '../session/backend.dart';
import 'repository_reads.dart';

enum RepositoryProblem {
  noCheckout,
  signedOut,
  cliMissing,
  unknownAuth,
  rateLimited,
  notFound,
  unreachable,
  other,
}

sealed class RepositoryRow {
  const RepositoryRow();

  String get key;
  String get title;
  String get url;
}

final class PullRequestRow extends RepositoryRow {
  const PullRequestRow(this.summary);

  final BridgePullRequestSummary summary;

  @override
  String get key => '${summary.number}';
  @override
  String get title => summary.title;
  @override
  String get url => summary.url;
}

final class IssueRow extends RepositoryRow {
  const IssueRow(this.summary);

  final BridgeIssueSummary summary;

  @override
  String get key => summary.reference.key;
  @override
  String get title => summary.title;
  @override
  String get url => summary.url;
}

final class RemoteBranchRow extends RepositoryRow {
  const RemoteBranchRow(this.branch);

  final BridgeRemoteBranch branch;

  @override
  String get key => branch.name;
  @override
  String get title => branch.shown;
  @override
  String get url => branch.pullRequest?.url ?? '';
}

final _trailingNumber = RegExp(r'(\d+)$');

int? numberOf(RepositoryRow row) => switch (row) {
  PullRequestRow(:final summary) => summary.number,
  IssueRow(:final summary) => int.tryParse(
    _trailingNumber.firstMatch(summary.displayKey)?.group(1) ?? '',
  ),
  RemoteBranchRow() => null,
};

class RepositoryQuery {
  const RepositoryQuery({
    required this.list,
    this.filters = const {},
    this.search = '',
  });

  final BridgeSourceList list;
  final Map<String, String> filters;
  final String search;

  String? filter(String field) => filters[field];

  @override
  bool operator ==(Object other) =>
      other is RepositoryQuery &&
      list == other.list &&
      search == other.search &&
      mapEquals(filters, other.filters);

  @override
  int get hashCode =>
      Object.hash(list, search, Object.hashAllUnordered(filters.entries));
}

final class _Read {
  const _Read({this.rows = const [], this.next, this.problem, this.text});

  final List<RepositoryRow> rows;
  final Object? next;
  final RepositoryProblem? problem;
  final String? text;
}

class RepositoryList extends ChangeNotifier {
  RepositoryList({
    this.interval = const Duration(minutes: 5),
    this.limitWait = const Duration(minutes: 1),
  });

  final Duration interval;
  final Duration limitWait;

  RepositoryReads? _reads;
  BridgeSourceRepository? _repository;
  String? _environment;
  void Function()? _onNotFound;

  RepositoryCheckout? _checkout;
  final _issueThreads = <String, List<BridgeIssueThread>>{};
  final _threadReads = <String>{};
  int _threadsGeneration = 0;

  RepositoryQuery? _query;
  RepositoryQuery? _shown;
  List<RepositoryRow> _rows = const [];
  List<RepositoryRow>? _waiting;
  int _pages = 1;
  Object? _next;
  int _generation = 0;
  Timer? _timer;
  Timer? _limitTimer;
  DateTime? _limitedUntil;
  bool _watching = false;
  bool _disposed = false;

  bool loading = false;
  RepositoryProblem? problem;
  String? problemText;
  DateTime? refreshedAt;

  List<RepositoryRow> get rows => _rows;
  bool get hasMore => _next != null && _query == _shown;
  bool get rateLimited => _limitedUntil?.isAfter(DateTime.now()) ?? false;
  BridgeSourceRepository? get repository => _repository;
  RepositoryCheckout? get checkout => _checkout;

  int get waitingCount {
    final waiting = _waiting;
    if (waiting == null) return 0;
    final known = {for (final row in _rows) row.key};
    return waiting.where((row) => !known.contains(row.key)).length;
  }

  void bind({
    required RepositoryReads reads,
    required BridgeSourceRepository repository,
    required String? environment,
    required void Function() onNotFound,
  }) {
    if (repository != _repository || environment != _environment) {
      _generation++;
      _query = null;
      _shown = null;
      _rows = const [];
      _waiting = null;
      _next = null;
      _checkout = null;
      loading = false;
      problem = null;
      problemText = null;
      forgetThreads();
    }
    _reads = reads;
    _repository = repository;
    _environment = environment;
    _onNotFound = onNotFound;
  }

  void forget() {
    _rows = const [];
    _shown = null;
    _waiting = null;
    _next = null;
    forgetThreads();
    notifyListeners();
  }

  List<BridgeIssueThread> threadsOf(IssueRow issue) {
    if (_issueThreads[issue.key] case final known?) return known;
    final checkout = _checkout;
    if (checkout != null && _threadReads.add(issue.key)) {
      unawaited(_readThreads(checkout, issue, _threadsGeneration));
    }
    return const [];
  }

  void forgetThreads() {
    _threadsGeneration++;
    _issueThreads.clear();
    _threadReads.clear();
  }

  Future<void> _readThreads(
    RepositoryCheckout checkout,
    IssueRow issue,
    int generation,
  ) async {
    List<BridgeIssueThread> threads;
    try {
      threads = await checkout.git.issueThreads(issue.summary.reference);
    } on Object {
      threads = const [];
    }
    if (_disposed || generation != _threadsGeneration) return;
    _threadReads.remove(issue.key);
    _issueThreads[issue.key] = threads;
    notifyListeners();
  }

  Future<void> refresh(RepositoryQuery query) async {
    if (_reads == null || rateLimited) return;
    _query = query;
    final generation = ++_generation;
    loading = true;
    notifyListeners();
    final read = await _readPages(query, generation);
    if (_disposed || generation != _generation) return;
    loading = false;
    _apply(read);
    notifyListeners();
  }

  Future<void> loadMore() async {
    final query = _query;
    final next = _next;
    if (query == null || next == null || !hasMore || loading) return;
    final generation = _generation;
    loading = true;
    notifyListeners();
    final read = await _readFrom(query, next);
    if (_disposed || generation != _generation) return;
    loading = false;
    if (read.problem case final problem?) {
      this.problem = problem;
      problemText = read.text;
    } else {
      final known = {for (final row in _rows) row.key};
      _rows = [
        ..._rows,
        for (final row in read.rows)
          if (known.add(row.key)) row,
      ];
      _pages++;
      _next = read.next;
    }
    notifyListeners();
  }

  Future<void> reread() async {
    forgetThreads();
    if (_query case final query?) await refresh(query);
  }

  void showWaiting() {
    final waiting = _waiting;
    if (waiting == null) return;
    final known = {for (final row in _rows) row.key};
    _rows = [
      for (final row in waiting)
        if (!known.contains(row.key)) row,
      ..._rows,
    ];
    _waiting = null;
    notifyListeners();
  }

  void watch(bool on) {
    _watching = on;
    _timer?.cancel();
    _timer = on
        ? Timer.periodic(interval, (_) {
            if (_query case final query?) unawaited(refresh(query));
          })
        : null;
    _armLimit();
  }

  Future<_Read> _readPages(RepositoryQuery query, int generation) async {
    var read = await _readFrom(query, null);
    final rows = [...read.rows];
    final pages = query == _shown ? _pages : 1;
    for (var page = 1; page < pages; page++) {
      if (read.problem != null || read.next == null) break;
      if (_disposed || generation != _generation) break;
      read = await _readFrom(query, read.next);
      rows.addAll(read.rows);
    }
    return _Read(
      rows: rows,
      next: read.next,
      problem: read.problem,
      text: read.text,
    );
  }

  Future<_Read> _readFrom(RepositoryQuery query, Object? cursor) async {
    final environment = _environment;
    if (!_reads!.connected(environment)) {
      return const _Read(problem: RepositoryProblem.unreachable);
    }
    try {
      final checkout = await _reads!.checkout(_repository!, environment);
      if (checkout == null) {
        return const _Read(problem: RepositoryProblem.noCheckout);
      }
      _checkout = checkout;
      final read = switch (query.list) {
        BridgeSourceList.pullRequests => await _pulls(checkout, query, cursor),
        BridgeSourceList.issues => await _issues(checkout, query, cursor),
        BridgeSourceList.branches => await _branches(checkout, query, cursor),
      };
      if (read.problem != RepositoryProblem.other) return read;
      return _Read(
        rows: read.rows,
        next: read.next,
        problem: await _authProblem(),
        text: read.text,
      );
    } on Object catch (error) {
      return _Read(problem: RepositoryProblem.other, text: '$error');
    }
  }

  Future<_Read> _pulls(
    RepositoryCheckout checkout,
    RepositoryQuery query,
    Object? cursor,
  ) async {
    final listing = await checkout.git.pullRequests(
      BridgePullRequestFilter(
        state: query.filter('state') ?? 'open',
        involvement: query.filter('involvement') ?? 'all',
        draft: _choice(query.filter('draft')),
        review: _choice(query.filter('review')),
        checks: _choice(query.filter('checks')),
        query: query.search.isEmpty ? null : query.search,
        projects: [checkout.root],
        cursors: cursor as List<BridgeListCursor>?,
      ),
    );
    return _result(
      listing.reason,
      listing.problems,
      rows: [for (final pr in listing.pullRequests) PullRequestRow(pr)],
      next: (listing.nextCursors?.isEmpty ?? true) ? null : listing.nextCursors,
    );
  }

  Future<_Read> _issues(
    RepositoryCheckout checkout,
    RepositoryQuery query,
    Object? cursor,
  ) async {
    final listing = await checkout.git.issues(
      BridgeIssueQuery(
        state: query.filter('state') ?? 'open',
        involvement: query.filter('involvement') ?? 'all',
        query: query.search.isEmpty ? null : query.search,
        labels: [?query.filter('labels')],
        assignee: query.filter('assignee'),
        hiddenProjects: const [],
        cursors: (cursor as List<BridgeIssueCursor>?) ?? const [],
        project: checkout.root,
      ),
    );
    return _result(
      listing.reason,
      listing.problems,
      rows: [for (final issue in listing.issues) IssueRow(issue)],
      next: listing.nextCursors.isEmpty ? null : listing.nextCursors,
    );
  }

  Future<_Read> _branches(
    RepositoryCheckout checkout,
    RepositoryQuery query,
    Object? cursor,
  ) async {
    final page = await checkout.git.remoteBranches(
      query.search,
      cursor: (cursor as int?) ?? 0,
      limit: 50,
    );
    final wanted = query.filter('pull_request');
    return _result(
      page.reason,
      page.problems,
      rows: [
        for (final branch in page.branches)
          if (wanted == null ||
              (wanted == 'with') == (branch.pullRequest != null))
            RemoteBranchRow(branch),
      ],
      next: page.next,
    );
  }

  _Read _result(
    BridgeReadProblem? reason,
    List<String> problems, {
    required List<RepositoryRow> rows,
    required Object? next,
  }) {
    final text = problems.isEmpty ? null : problems.join('\n');
    final problem = switch (reason) {
      null => text == null ? null : RepositoryProblem.other,
      BridgeReadProblem.signedOut => RepositoryProblem.signedOut,
      BridgeReadProblem.cliMissing => RepositoryProblem.cliMissing,
      BridgeReadProblem.rateLimited => RepositoryProblem.rateLimited,
      BridgeReadProblem.notFound ||
      BridgeReadProblem.noAccess => RepositoryProblem.notFound,
      BridgeReadProblem.unreachable => RepositoryProblem.unreachable,
      BridgeReadProblem.other => RepositoryProblem.other,
    };
    return _Read(rows: rows, next: next, problem: problem, text: text);
  }

  Future<RepositoryProblem> _authProblem() async {
    final status = await _reads!.githubStatus(_environment);
    return switch (status.state) {
      BridgeGitHubState.signedIn => RepositoryProblem.other,
      BridgeGitHubState.signedOut => RepositoryProblem.signedOut,
      BridgeGitHubState.cliMissing => RepositoryProblem.cliMissing,
      BridgeGitHubState.unknown => RepositoryProblem.unknownAuth,
    };
  }

  void _apply(_Read read) {
    problem = read.problem;
    problemText = read.text;
    if (read.problem == RepositoryProblem.rateLimited) _startLimit();
    switch (read.problem) {
      case null:
        break;
      case RepositoryProblem.notFound:
        _onNotFound?.call();
        return;
      case RepositoryProblem.noCheckout:
        _rows = const [];
        _waiting = null;
        _next = null;
        return;
      default:
        return;
    }
    final fresh = {for (final row in read.rows) row.key: row};
    final kept = [
      if (_query == _shown)
        for (final row in _rows) ?fresh[row.key],
    ];
    if (kept.isEmpty) {
      _rows = fresh.values.toList();
      _waiting = null;
    } else {
      final known = {for (final row in kept) row.key};
      final added = fresh.values.toList();
      final older = 1 + added.lastIndexWhere((row) => known.contains(row.key));
      final arrived = [
        for (final row in added.take(older))
          if (!known.contains(row.key)) row,
      ];
      _rows = [...kept, ...added.skip(older)];
      _waiting = arrived.isEmpty ? null : arrived;
    }
    if (_query != _shown) _pages = 1;
    _shown = _query;
    _next = read.next;
    refreshedAt = DateTime.now();
  }

  void _startLimit() {
    _limitedUntil = DateTime.now().add(limitWait);
    _armLimit();
  }

  void _armLimit() {
    _limitTimer?.cancel();
    _limitTimer = null;
    final until = _limitedUntil;
    if (until == null || !_watching) return;
    _limitTimer = Timer(until.difference(DateTime.now()), () {
      _limitedUntil = null;
      _limitTimer = null;
      notifyListeners();
    });
  }

  @override
  void dispose() {
    _disposed = true;
    _timer?.cancel();
    _limitTimer?.cancel();
    super.dispose();
  }

  static String? _choice(String? value) =>
      value == null || value == 'all' ? null : value;
}

class RepositoryCache {
  final _lists = <String, RepositoryList>{};
  final _stuck = ValueNotifier<Set<String>>(const {});

  ValueListenable<Set<String>> get stuckSources => _stuck;

  RepositoryList of(String key) =>
      _lists.putIfAbsent(key, () => RepositoryList()..addListener(_restuck));

  Iterable<RepositoryRow> rowsOf(String source) => [
    for (final entry in _lists.entries)
      if (entry.key.startsWith('$source/')) ...entry.value.rows,
  ];

  bool stuck(String source) => _stuck.value.contains(source);

  void _restuck() {
    final stuck = {
      for (final MapEntry(:key, value: list) in _lists.entries)
        if (list.problem != null &&
            list.problem != RepositoryProblem.noCheckout)
          key.split('/').first,
    };
    if (!setEquals(stuck, _stuck.value)) _stuck.value = stuck;
  }

  Future<void> refresh(String source) => Future.wait([
    for (final MapEntry(:key, value: list) in _lists.entries)
      if (key.startsWith('$source/') && !list._watching) list.reread(),
  ]);

  void forget(String source) {
    final lists = [
      for (final entry in _lists.entries)
        if (entry.key.startsWith('$source/')) entry.value,
    ];
    for (final list in lists) {
      list.forget();
    }
  }

  void drop(String source) {
    final keys = [
      for (final key in _lists.keys)
        if (key.startsWith('$source/')) key,
    ];
    for (final key in keys) {
      _lists.remove(key)?.dispose();
    }
    _restuck();
  }

  void dispose() {
    for (final list in _lists.values) {
      list.dispose();
    }
    _lists.clear();
    _stuck.dispose();
  }
}
