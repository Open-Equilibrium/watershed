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

typedef RowTarget = ({
  String? environment,
  String? project,
  String tracker,
  String endpoint,
  String repository,
  String item,
});

sealed class RepositoryRow({
  required final RowTarget target,
  required final String title,
  required final String url,
});

final class PullRequestRow(
  final PullRequestSummary summary, {
  String? environment,
  String? project,
}) extends RepositoryRow {
  this
    : super(
        target: (
          environment: environment,
          project: summary.project ?? project,
          tracker: 'pull request',
          endpoint: Uri.tryParse(summary.url)?.authority ?? '',
          repository: summary.repository,
          item: '${summary.number}',
        ),
        title: summary.title,
        url: summary.url,
      );
}

final class IssueRow(final IssueSummary summary, {String? environment})
    extends RepositoryRow {
  this
    : super(
        target: (
          environment: environment,
          project: summary.reference.projectId,
          tracker: summary.reference.tracker,
          endpoint: summary.reference.host,
          repository: summary.reference.scope,
          item: summary.reference.key,
        ),
        title: summary.title,
        url: summary.url,
      );
}

final class RemoteBranchRow(
  final BridgeRemoteBranch branch, {
  String? environment,
  String? project,
}) extends RepositoryRow {
  this
    : super(
        target: (
          environment: environment,
          project: project,
          tracker: 'branch',
          endpoint: branch.remote,
          repository: '',
          item: branch.name,
        ),
        title: branch.shown,
        url: branch.pullRequest?.url ?? '',
      );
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
  final RepositoryCheckout? checkout,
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

  RepositoryCheckout? checkout;
  final _issueThreads = <RowTarget, List<IssueThread>>{};
  int _threadsGeneration = 0;

  RepositoryQuery? asked;
  RepositoryQuery? _shown;
  List<RepositoryRow> _all = const [];
  Set<RowTarget> _arrived = const {};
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

  List<RepositoryRow> rows = const [];
  bool get hasMore => _next.isNotEmpty && asked == _shown;
  bool hasMoreOf(String part) => hasMore && _asked(part).isNotEmpty;
  bool get rateLimited => _limitedUntil?.isAfter(.now()) ?? false;

  int get waitingCount => _arrived.isEmpty || _shown?.list != .branches
      ? _arrived.length
      : _all
            .where((row) => _arrived.contains(row.target) && _matches(row))
            .length;

  bool _matches(RepositoryRow row) {
    if (row is! RemoteBranchRow) return true;
    final wanted = _shown?.filter('pull_request');
    return wanted == null ||
        (wanted == 'with') == (row.branch.pullRequest != null);
  }

  void _hold(List<RepositoryRow> all, [Set<RowTarget> arrived = const {}]) {
    _all = all;
    _arrived = arrived;
    rows = [
      for (final row in all)
        if (!arrived.contains(row.target) && _matches(row)) row,
    ];
  }

  void bind(ListScope scope, {required void Function() onNotFound}) {
    if (scope != _scope) {
      _generation++;
      asked = null;
      _shown = null;
      _hold(const []);
      _next = const [];
      checkout = null;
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
    _hold(const []);
    _shown = null;
    _next = const [];
    forgetThreads();
    notifyListeners();
  }

  List<IssueThread> threadsOf(IssueRow issue) {
    if (_issueThreads[issue.target] case final known?) return known;
    if (checkout case final checkout?) {
      _issueThreads[issue.target] = const [];
      unawaited(_readThreads(checkout, issue, _threadsGeneration));
    }
    return const [];
  }

  void forgetThreads() {
    _threadsGeneration++;
    _issueThreads.clear();
  }

  Future<void> _readThreads(
    RepositoryCheckout checkout,
    IssueRow issue,
    int generation,
  ) async {
    final List<IssueThread> threads;
    try {
      threads = await checkout.git.issueThreads(issue.summary.reference);
    } on Object {
      return;
    }
    if (_disposed || generation != _threadsGeneration) return;
    _issueThreads[issue.target] = threads;
    notifyListeners();
  }

  Future<void> refresh(RepositoryQuery query) async {
    if (_scope == null) return;
    asked = query;
    if (rateLimited) return;
    final generation = ++_generation;
    loading = true;
    loadingMore = null;
    notifyListeners();
    final read = await _readPages(query, generation);
    if (_disposed || generation != _generation) return;
    loading = false;
    _apply(read);
    if (read.problem == null) unawaited(_linkBranches(read, generation));
    notifyListeners();
  }

  bool get _parted => _scope!.mixed && asked?.list == .issues;

  String _partOf(_Cursor cursor) => _parted ? cursor.key.split(' ').first : '';

  List<String> get parts => _parted
      ? {
          for (final tracker in issues?.trackers ?? const <IssueTracker>[])
            if (rows.any((row) => partOf(row) == tracker.host) ||
                hasMoreOf(tracker.host))
              tracker.host,
          for (final row in rows) partOf(row),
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
    final query = asked;
    if (query == null || !hasMoreOf(part) || loading) return;
    final generation = _generation;
    loading = true;
    loadingMore = part;
    moreFailed.remove(part);
    notifyListeners();
    final read = await _readFrom(query, _asked(part), checkout);
    if (_disposed || generation != _generation) return;
    loading = false;
    loadingMore = null;
    switch (read.problem) {
      case null:
        final known = {for (final row in _all) row.target};
        _hold([
          ..._all,
          for (final row in read.rows)
            if (known.add(row.target)) row,
        ], _arrived);
        unawaited(_linkBranches(read, generation));
        _depth[part] = (_depth[part] ?? 0) + 1;
        _next = _left(_next, part, read);
        notes = {...notes, ...read.notes}.toList();
      case .other:
        moreFailed[part] = read.text ?? '';
      case final problem:
        this.problem = problem;
        problemText = read.text;
        if (problem == .rateLimited) _startLimit();
    }
    notifyListeners();
  }

  Future<void> reread() async {
    forgetThreads();
    if (asked case final query?) await refresh(query);
  }

  void showWaiting() {
    _hold(_all);
    notifyListeners();
  }

  void watch(bool on) {
    _watching = on;
    _timer?.cancel();
    _timer = on
        ? Timer.periodic(interval, (_) {
            if (asked case final query?) unawaited(refresh(query));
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
        final read = await _readFrom(query, asked, first.checkout);
        if (_disposed || generation != _generation) return first;
        if (read.problem != null) return read;
        rows.addAll(read.rows);
        notes.addAll(read.notes);
        next = _left(next, part, read);
      }
    }
    return _Read(
      checkout: first.checkout,
      rows: rows,
      next: next,
      notes: [...notes],
      issues: first.issues,
    );
  }

  Future<_Read> _readFrom(
    RepositoryQuery query,
    List<_Cursor> cursors, [
    RepositoryCheckout? known,
  ]) async {
    final scope = _scope!;
    if (!scope.connected) {
      return const _Read(problem: .unreachable);
    }
    try {
      final checkout = known ?? await scope.checkout();
      if (checkout == null) {
        return const _Read(problem: .noCheckout);
      }
      final read = switch (query.list) {
        .pullRequests => await _pulls(scope, checkout, query, cursors),
        .issues => await _issues(scope, checkout, query, cursors),
        .branches => await _branches(scope, checkout, query, cursors),
      };
      if (read.problem != .other || scope.forge != 'GitHub') return read;
      return _Read(
        checkout: checkout,
        problem: await _authProblem(scope),
        text: read.text,
        issues: read.issues,
      );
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
      scope,
      checkout,
      listing.reason,
      listing.problems,
      rows: [
        for (final pr in listing.pullRequests)
          PullRequestRow(
            pr,
            environment: checkout.environment,
            project: scope.several ? null : checkout.root,
          ),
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
      scope,
      checkout,
      listing.reason,
      listing.problems,
      issues: listing,
      rows: [
        for (final issue in listing.issues)
          IssueRow(issue, environment: checkout.environment),
      ],
      next: [
        for (final next in listing.nextCursors)
          (key: next.key, cursor: next.cursor),
      ],
    );
  }

  Future<_Read> _branches(
    ListScope scope,
    RepositoryCheckout checkout,
    RepositoryQuery query,
    List<_Cursor> cursors,
  ) async {
    final page = await checkout.git.remoteBranches(
      query.search,
      cursor: (cursors.firstOrNull?.cursor as int?) ?? 0,
      limit: 50,
    );
    return _result(
      scope,
      checkout,
      page.reason,
      page.problems,
      rows: [
        for (final branch in page.branches)
          RemoteBranchRow(
            branch,
            environment: checkout.environment,
            project: checkout.root,
          ),
      ],
      next: [if (page.next case final next?) (key: '', cursor: next)],
    );
  }

  Future<void> _linkBranches(_Read read, int generation) async {
    if (_shown?.list != .branches || read.checkout == null) return;
    final names = [
      for (final row in read.rows.whereType<RemoteBranchRow>())
        if (row.branch.pullRequest == null) row.branch.name,
    ];
    if (names.isEmpty) return;
    final Map<String, PullRequestSummary> links;
    try {
      links = await read.checkout!.git.branchLinks(names);
    } on Object {
      return;
    }
    if (_disposed ||
        generation != _generation ||
        _shown == null ||
        links.isEmpty) {
      return;
    }
    _hold([
      for (final row in _all)
        if (row is RemoteBranchRow && links.containsKey(row.branch.name))
          RemoteBranchRow(
            BridgeRemoteBranch(
              name: row.branch.name,
              shown: row.branch.shown,
              remote: row.branch.remote,
              default_: row.branch.default_,
              pullRequest: links[row.branch.name],
            ),
            environment: row.target.environment,
            project: row.target.project,
          )
        else
          row,
    ], _arrived);
    notifyListeners();
  }

  _Read _result(
    ListScope scope,
    RepositoryCheckout checkout,
    ReadProblem? reason,
    List<String> problems, {
    required List<RepositoryRow> rows,
    required List<_Cursor> next,
    BridgeIssueListing? issues,
  }) {
    final text = problems.isEmpty ? null : problems.join('\n');
    final problem = switch (reason) {
      _ when scope.mixed && (rows.isNotEmpty || reason == null) => null,
      null => text == null ? null : RepositoryProblem.other,
      .signedOut => RepositoryProblem.signedOut,
      .cliMissing => RepositoryProblem.cliMissing,
      .rateLimited => RepositoryProblem.rateLimited,
      .notFound || .noAccess when !scope.several => RepositoryProblem.notFound,
      .unreachable => RepositoryProblem.unreachable,
      _ => RepositoryProblem.other,
    };
    return _Read(
      checkout: checkout,
      rows: rows,
      next: next,
      notes: problems,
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
    issues = read.issues ?? issues;
    if (read.problem == .rateLimited) _startLimit();
    switch (read.problem) {
      case null:
        break;
      case .notFound:
        _onNotFound?.call();
        return;
      case .noCheckout:
        _hold(const []);
        _next = const [];
        return;
      default:
        return;
    }
    checkout = read.checkout;
    final all = {for (final row in read.rows) row.target: row}.values.toList();
    final known = {
      if (asked == _shown)
        for (final row in _all)
          if (!_arrived.contains(row.target)) row.target,
    };
    final last = all.lastIndexWhere((row) => known.contains(row.target));
    if (asked != _shown) _depth.clear();
    _shown = asked;
    _hold(all, {
      for (final (at, row) in all.indexed)
        if (at < last && !known.contains(row.target)) row.target,
    });
    moreFailed.clear();
    notes = read.notes;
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
    for (final entry in _under(source)) ...entry.value.rows,
  ];

  Iterable<MapEntry<String, RepositoryList>> _under(String source) =>
      _lists.entries.where((entry) => entry.key.startsWith('$source/'));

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
    for (final MapEntry(value: list) in _under(source))
      if (!list._watching) list.reread(),
  ]);

  void forget(String source) {
    for (final entry in _under(source).toList()) {
      entry.value.forget();
    }
  }

  void drop(String source) {
    for (final entry in _under(source).toList()) {
      _lists.remove(entry.key)?.dispose();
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
