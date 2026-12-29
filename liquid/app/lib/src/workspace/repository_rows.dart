import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/git.dart';
import '../rust/api/source.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/backend.dart';
import 'list_place.dart';

enum RepositoryProblem() {
  noCheckout,
  signedOut,
  cliMissing,
  unknownAuth,
  rateLimited,
  notFound,
  unreachable,
  other,
}

String _keyIn(String? origin, String key) =>
    origin == null ? key : '$origin#$key';

String _originOf(IssueRef issue) =>
    '${issue.projectId} ${issue.host}/${issue.scope}';

sealed class const RepositoryRow() {
  String get key;
  String get title;
  String get url;
}

final class const PullRequestRow(
  final PullRequestSummary summary, {
  final String? origin,
}) extends RepositoryRow {
  @override
  String get key => _keyIn(origin, '${summary.number}');
  @override
  String get title => summary.title;
  @override
  String get url => summary.url;
}

final class const IssueRow(final IssueSummary summary, {final String? origin})
    extends RepositoryRow {
  @override
  String get key => _keyIn(origin, summary.reference.key);
  @override
  String get title => summary.title;
  @override
  String get url => summary.url;
}

final class const RemoteBranchRow(final BridgeRemoteBranch branch)
    extends RepositoryRow {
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

class const RepositoryQuery({
  required final BridgeSourceList list,
  final Map<String, String> filters = const {},
  final String search = '',
  final List<String> labels = const [],
  final List<String> hidden = const [],
  final String? tracker,
  final String? sort,
}) {
  String? filter(String field) => filters[field];

  @override
  bool operator ==(Object other) =>
      other is RepositoryQuery &&
      list == other.list &&
      search == other.search &&
      tracker == other.tracker &&
      sort == other.sort &&
      listEquals(labels, other.labels) &&
      listEquals(hidden, other.hidden) &&
      mapEquals(filters, other.filters);

  @override
  int get hashCode => Object.hash(
    list,
    search,
    tracker,
    sort,
    Object.hashAll(labels),
    Object.hashAll(hidden),
    Object.hashAllUnordered(filters.keys),
  );
}

typedef _Cursor = ({String key, Object cursor});

final class const _Read({
  final List<RepositoryRow> rows = const [],
  final List<_Cursor> next = const [],
  final RepositoryProblem? problem,
  final String? text,
  final List<String> notes = const [],
  final BridgeIssueListing? issues,
});

class RepositoryList({
  final Duration interval = const Duration(minutes: 5),
  final Duration limitWait = const Duration(minutes: 1),
}) extends ChangeNotifier {
  ListScope? _scope;
  void Function()? _onNotFound;

  RepositoryCheckout? _checkout;
  final _issueThreads = <String, List<IssueThread>>{};
  final _threadReads = <String>{};
  int _threadsGeneration = 0;

  RepositoryQuery? _query;
  RepositoryQuery? _shown;
  List<RepositoryRow> _rows = const [];
  List<RepositoryRow>? _waiting;
  final _depth = <String, int>{};
  List<_Cursor> _next = const [];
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
  List<String> notes = const [];
  BridgeIssueListing? issues;
  String? loadingMore;
  final moreFailed = <String, String>{};

  List<RepositoryRow> get rows => _rows;
  bool get hasMore => _next.isNotEmpty && _query == _shown;
  bool hasMoreOf(String part) => hasMore && _asked(part).isNotEmpty;
  bool get rateLimited => _limitedUntil?.isAfter(.now()) ?? false;
  RepositoryCheckout? get checkout => _checkout;

  int get waitingCount {
    final waiting = _waiting;
    if (waiting == null) return 0;
    final known = {for (final row in _rows) row.key};
    return waiting.where((row) => !known.contains(row.key)).length;
  }

  void bind(ListScope scope, {required void Function() onNotFound}) {
    if (scope != _scope) {
      _generation++;
      _query = null;
      _shown = null;
      _rows = const [];
      _waiting = null;
      _next = const [];
      _checkout = null;
      notes = const [];
      issues = null;
      loading = false;
      problem = null;
      problemText = null;
      forgetThreads();
    }
    _scope = scope;
    _onNotFound = onNotFound;
  }

  void forget() {
    _rows = const [];
    _shown = null;
    _waiting = null;
    _next = const [];
    forgetThreads();
    notifyListeners();
  }

  List<IssueThread> threadsOf(IssueRow issue) {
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
    List<IssueThread> threads;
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
    if (_scope == null || rateLimited) return;
    _query = query;
    final generation = ++_generation;
    loading = true;
    loadingMore = null;
    notifyListeners();
    final read = await _readPages(query, generation);
    if (_disposed || generation != _generation) return;
    loading = false;
    _apply(read);
    notifyListeners();
  }

  bool get _parted => _scope!.mixed && _query?.list == .issues;

  String _partOf(_Cursor cursor) => _parted ? cursor.key.split(' ').first : '';

  List<String> get parts => _parted
      ? {
          for (final tracker in issues?.trackers ?? const <IssueTracker>[])
            if (_rows.any((row) => partOf(row) == tracker.host) ||
                hasMoreOf(tracker.host))
              tracker.host,
          for (final row in _rows) partOf(row),
          for (final cursor in _next) _partOf(cursor),
        }.toList()
      : const [''];

  String partOf(RepositoryRow row) =>
      _parted && row is IssueRow ? row.summary.reference.host : '';

  List<_Cursor> _asked(String part, [List<_Cursor>? next]) => [
    for (final cursor in next ?? _next)
      if (_partOf(cursor) == part) cursor,
  ];

  List<_Cursor> _left(List<_Cursor> next, String part, _Read read) => [
    for (final cursor in next)
      if (_partOf(cursor) != part) cursor,
    ...read.next,
  ];

  Future<void> loadMore([String part = '']) async {
    final query = _query;
    if (query == null || !hasMoreOf(part) || loading) return;
    final generation = _generation;
    loading = true;
    loadingMore = part;
    moreFailed.remove(part);
    notifyListeners();
    final read = await _readFrom(query, _asked(part));
    if (_disposed || generation != _generation) return;
    loading = false;
    loadingMore = null;
    switch (read.problem) {
      case null:
        final known = {for (final row in _rows) row.key};
        _rows = [
          ..._rows,
          for (final row in read.rows)
            if (known.add(row.key)) row,
        ];
        _depth[part] = (_depth[part] ?? 0) + 1;
        _next = _left(_next, part, read);
        notes = {...notes, ...read.notes}.toList();
      case .other:
        moreFailed[part] = read.text ?? '';
      case final problem:
        this.problem = problem;
        problemText = read.text;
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
    final first = await _readFrom(query, const []);
    if (first.problem != null) return first;
    final rows = [...first.rows];
    final notes = {...first.notes};
    var next = first.next;
    final depth = query == _shown ? {..._depth} : const <String, int>{};
    for (final MapEntry(key: part, value: pages) in depth.entries) {
      for (var page = 0; page < pages; page++) {
        final asked = _asked(part, next);
        if (asked.isEmpty) break;
        final read = await _readFrom(query, asked);
        if (_disposed || generation != _generation) return first;
        if (read.problem != null) return read;
        rows.addAll(read.rows);
        notes.addAll(read.notes);
        next = _left(next, part, read);
      }
    }
    return _Read(
      rows: rows,
      next: next,
      notes: [...notes],
      issues: first.issues,
    );
  }

  Future<_Read> _readFrom(RepositoryQuery query, List<_Cursor> cursors) async {
    final scope = _scope!;
    if (!scope.connected) {
      return const _Read(problem: .unreachable);
    }
    try {
      final checkout = await scope.checkout();
      if (checkout == null) {
        return const _Read(problem: .noCheckout);
      }
      _checkout = checkout;
      final read = switch (query.list) {
        .pullRequests => await _pulls(scope, checkout, query, cursors),
        .issues => await _issues(scope, checkout, query, cursors),
        .branches => await _branches(checkout, query, cursors),
      };
      if (read.problem != .other || scope.forge != 'GitHub') return read;
      return _Read(problem: await _authProblem(scope), text: read.text);
    } on Object catch (error) {
      return _Read(problem: .other, text: '$error');
    }
  }

  Future<_Read> _pulls(
    ListScope scope,
    RepositoryCheckout checkout,
    RepositoryQuery query,
    List<_Cursor> cursors,
  ) async {
    final listing = await checkout.git.pullRequests(
      BridgePullRequestFilter(
        state: query.filter('state') ?? 'open',
        involvement: query.filter('involvement') ?? 'all',
        draft: _choice(query.filter('draft')),
        review: _choice(query.filter('review')),
        checks: _choice(query.filter('checks')),
        query: query.search.isEmpty ? null : query.search,
        projects: scope.projectsOf(checkout),
        cursors: cursors.isEmpty
            ? null
            : [
                for (final (:key, :cursor) in cursors)
                  BridgeListCursor(key: key, cursor: cursor as String),
              ],
      ),
    );
    return _result(
      listing.reason,
      listing.problems,
      rows: [
        for (final pr in listing.pullRequests)
          PullRequestRow(pr, origin: scope.several ? pr.project : null),
      ],
      next: [
        for (final next in listing.nextCursors ?? const <BridgeListCursor>[])
          (key: next.key, cursor: next.cursor),
      ],
    );
  }

  Future<_Read> _issues(
    ListScope scope,
    RepositoryCheckout checkout,
    RepositoryQuery query,
    List<_Cursor> cursors,
  ) async {
    final listing = await checkout.git.issues(
      BridgeIssueQuery(
        state: query.filter('state') ?? 'open',
        involvement: query.filter('involvement') ?? 'all',
        query: query.search.isEmpty ? null : query.search,
        labels: query.labels,
        assignee: query.filter('assignee'),
        sort: query.sort,
        hiddenProjects: query.hidden,
        host: query.tracker,
        cursors: [
          for (final (:key, :cursor) in cursors)
            BridgeIssueCursor(key: key, cursor: cursor as String),
        ],
        project: scope.projectOf(checkout),
      ),
    );
    return _result(
      listing.reason,
      listing.problems,
      issues: listing,
      rows: [
        for (final issue in listing.issues)
          IssueRow(
            issue,
            origin: scope.several ? _originOf(issue.reference) : null,
          ),
      ],
      next: [
        for (final next in listing.nextCursors)
          (key: next.key, cursor: next.cursor),
      ],
    );
  }

  Future<_Read> _branches(
    RepositoryCheckout checkout,
    RepositoryQuery query,
    List<_Cursor> cursors,
  ) async {
    final page = await checkout.git.remoteBranches(
      query.search,
      cursor: (cursors.firstOrNull?.cursor as int?) ?? 0,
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
      next: [if (page.next case final next?) (key: '', cursor: next)],
    );
  }

  _Read _result(
    ReadProblem? reason,
    List<String> problems, {
    required List<RepositoryRow> rows,
    required List<_Cursor> next,
    BridgeIssueListing? issues,
  }) {
    if (_scope!.mixed &&
        (rows.isNotEmpty || reason == null || _scope!.several)) {
      return _Read(rows: rows, next: next, notes: problems, issues: issues);
    }
    final text = problems.isEmpty ? null : problems.join('\n');
    final problem = switch (reason) {
      null => text == null ? null : RepositoryProblem.other,
      .signedOut => RepositoryProblem.signedOut,
      .cliMissing => RepositoryProblem.cliMissing,
      .rateLimited => RepositoryProblem.rateLimited,
      .notFound || .noAccess => RepositoryProblem.notFound,
      .unreachable => RepositoryProblem.unreachable,
      .other => RepositoryProblem.other,
    };
    return _Read(
      rows: rows,
      next: next,
      problem: problem,
      text: text,
      issues: issues,
    );
  }

  Future<RepositoryProblem> _authProblem(ListScope scope) async {
    final status = await scope.githubStatus();
    return switch (status.state) {
      .signedIn => .other,
      .signedOut => .signedOut,
      .cliMissing => .cliMissing,
      .unknown => .unknownAuth,
    };
  }

  void _apply(_Read read) {
    problem = read.problem;
    problemText = read.text;
    if (read.problem == .rateLimited) _startLimit();
    switch (read.problem) {
      case null:
        break;
      case .notFound:
        _onNotFound?.call();
        return;
      case .noCheckout:
        _rows = const [];
        _waiting = null;
        _next = const [];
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
    if (_query != _shown) _depth.clear();
    moreFailed.clear();
    notes = read.notes;
    issues = read.issues;
    _shown = _query;
    _next = read.next;
    refreshedAt = .now();
  }

  void _startLimit() {
    _limitedUntil = .now().add(limitWait);
    _armLimit();
  }

  void _armLimit() {
    _limitTimer?.cancel();
    _limitTimer = null;
    final until = _limitedUntil;
    if (until == null || !_watching) return;
    _limitTimer = Timer(until.difference(.now()), () {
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

class RepositoryCache() {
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
        if (list.problem != null && list.problem != .noCheckout)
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
