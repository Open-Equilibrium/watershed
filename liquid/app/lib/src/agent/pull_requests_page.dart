import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../diff/diff_settings.dart';
import '../rust/api/git.dart';
import '../session/backend.dart';
import '../menu.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'failures.dart';
import 'git_list.dart';
import 'git_scope_notice.dart';
import 'page_notice.dart';
import 'pull_request_checks.dart';
import 'pull_request_order.dart';
import 'pull_request_summary_row.dart';
import 'pull_request_tab.dart';

enum _Filter(final List<(String, String)> options, final String initial) {
  state([
    ('all', 'All'),
    ('open', 'Open'),
    ('closed', 'Closed'),
    ('merged', 'Merged'),
  ], 'open'),
  involvement([
    ('all', 'All'),
    ('reviewing', 'Reviewing'),
    ('authored', 'Authored'),
  ], 'all'),
  draft([
    ('all', 'All'),
    ('only', 'Drafts only'),
    ('hide', 'Hide drafts'),
  ], 'all'),
  review([('all', 'All'), ...reviewDecisions], 'all'),
  checks([
    ('all', 'All'),
    ('passing', 'Passing'),
    ('failing', 'Failing'),
  ], 'all'),
}

class const PullRequestsPage({
  super.key,
  required final SessionState state,
  required final VoidCallback onClose,
  final DiffSettingsController? diffSettings,
}) extends StatefulWidget {
  @override
  State<PullRequestsPage> createState() => _PullRequestsPageState();
}

class _PullRequestsPageState() extends GitListState<PullRequestsPage> {
  final _filters = <_Filter, String>{};
  final _sizes = PullRequestSizes();
  var _sort = PullRequestSort.ready;
  var _listed = const <BridgePullRequestSummary>[];
  var _cursors = const <BridgeListCursor>[];
  final _moreProblems = <String>{};
  String? _moreFailed;
  var _loadingMore = false;
  var _listReads = 0;
  String _query = '';
  @override
  SessionState get session => widget.state;
  late Future<BridgePullRequestListing?> _listing = _read();
  GitScope? _scope;
  GitScope? _openScope;
  BridgeBranchPullRequest? _open;
  String? _openProject;
  late GitBackend _openGit;
  Future<BridgePullRequestDetail?>? _detail;

  @override
  void dispose() {
    _sizes.dispose();
    super.dispose();
  }

  void _measure() {
    final scope = _scope;
    if (scope == null || !_sort.measures || !mounted) return;
    unawaited(
      _sizes.read(pages.checkout(scope), _listed, project: scope.project),
    );
  }

  Future<BridgePullRequestListing> _page(
    GitScope scope, [
    List<BridgeListCursor>? cursors,
  ]) => pages
      .checkout(scope)
      .pullRequests(
        BridgePullRequestFilter(
          state: _filters[_Filter.state] ?? _Filter.state.initial,
          involvement:
              _filters[_Filter.involvement] ?? _Filter.involvement.initial,
          draft: _filters[_Filter.draft],
          review: _filters[_Filter.review],
          checks: _filters[_Filter.checks],
          query: _query.isEmpty ? null : _query,
          projects: scope.projects,
          cursors: cursors,
        ),
      );

  Future<BridgePullRequestListing?> _read() async {
    final read = ++_listReads;
    _loadingMore = false;
    final scope = _scope = await pages.scope();
    if (scope == null || !mounted) {
      return const BridgePullRequestListing(pullRequests: [], problems: []);
    }
    final listing = await session.tryRead(
      _page(scope),
      'Could not list pull requests',
    );
    if (read != _listReads) return listing;
    _listed = listing?.pullRequests ?? const [];
    _cursors = listing?.nextCursors ?? const [];
    _moreFailed = null;
    _moreProblems.clear();
    _measure();
    return listing;
  }

  Future<void> _loadMore() async {
    final scope = _scope;
    if (scope == null || _loadingMore) return;
    final read = _listReads;
    setState(() {
      _loadingMore = true;
      _moreFailed = null;
    });
    try {
      final page = await _page(scope, _cursors);
      if (read != _listReads || !mounted) return;
      final known = {for (final pull in _listed) pull.url};
      _listed = [
        ..._listed,
        for (final pull in page.pullRequests)
          if (known.add(pull.url)) pull,
      ];
      _cursors = page.nextCursors ?? const [];
      _moreProblems.addAll(page.problems);
      _measure();
    } on Object catch (error) {
      if (read == _listReads) _moreFailed = '$error';
    } finally {
      if (read == _listReads && mounted) setState(() => _loadingMore = false);
    }
  }

  void _reload() {
    setState(() {
      _listing = _read();
    });
  }

  void _openPullRequest(BridgePullRequestSummary summary) {
    final scope = _scope;
    if (scope == null) return;
    final project = summary.project ?? scope.project;
    if (project == null) {
      widget.state.notify(
        .error,
        'T3 no longer knows the project of pull request #${summary.number}.',
      );
      return;
    }
    setState(() {
      _openScope = scope;
      _openProject = project;
      _openGit = pages.checkout(scope, project);
      _open = BridgeBranchPullRequest(
        number: summary.number,
        title: summary.title,
        url: summary.url,
        state: summary.state,
        draft: summary.draft,
        base: summary.base,
      );
      _detail = _readDetail(summary.number);
    });
  }

  Future<BridgePullRequestDetail?> _readDetail(int number) => session.tryRead(
    _openGit.pullRequest(number),
    'Could not read this pull request',
  );

  Future<void> _refreshDetail(String project, int number) async {
    final read = _readDetail(number);
    if (await read == null ||
        !mounted ||
        _open?.number != number ||
        _openProject != project) {
      return;
    }
    setState(() {
      _detail = read;
    });
  }

  @override
  Widget build(BuildContext context) {
    final open = _open;
    return page(
      title: 'Pull requests',
      onClose: widget.onClose,
      back: open == null ? null : () => setState(() => _open = null),
      body: open == null ? _list() : _detailView(open),
      filters: open != null
          ? null
          : [
              for (final filter in _Filter.values)
                Segments<String>(
                  options: filter.options,
                  dense: filter == _Filter.review,
                  selected: _filters[filter] ?? filter.initial,
                  onSelect: (value) {
                    if (value == filter.initial) {
                      _filters.remove(filter);
                    } else {
                      _filters[filter] = value;
                    }
                    _reload();
                  },
                ),
              searchField('pull requests', (query) {
                _query = query;
                _reload();
              }, suffix: '…'),
              MenuButton<PullRequestSort>(
                key: const Key('sort'),
                width: 220,
                trigger: (open) => SecondaryButton(
                  label: 'Sort',
                  icon: LucideIcons.arrowUp,
                  onPressed: open,
                ),
                onSelected: (sort) {
                  setState(() => _sort = sort);
                  _measure();
                },
                entries: (choose) => [
                  for (final sort in PullRequestSort.values)
                    MenuRow(
                      label: sort.label,
                      checked: sort == _sort,
                      onTap: () => choose(sort),
                    ),
                ],
              ),
            ],
    );
  }

  Widget _list() => listing(_listing, 'pull requests', (listed) {
    if (_scope == null) {
      return GitScopeNotice.unscoped(
        widget.state,
        title: 'No Git projects in this workspace',
        detail:
            'Add a project, and the pull requests from its repository '
            'appear here.',
      );
    }
    final unfiltered = _query.isEmpty && _filters.isEmpty;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        for (final problem in {...listed.problems, ..._moreProblems})
          GitProblem(problem),
        Expanded(
          child: _listed.isEmpty && _cursors.isEmpty
              ? PageNotice(unfiltered ? 'No pull requests yet.' : 'No results')
              : ListenableBuilder(
                  listenable: _sizes,
                  builder: (context, _) => ListView(
                    children: [
                      ..._rows(_listed),
                      if (_cursors.isNotEmpty)
                        LoadMoreRow(
                          loading: _loadingMore,
                          failed: _moreFailed,
                          onLoad: () => unawaited(_loadMore()),
                        ),
                    ],
                  ),
                ),
        ),
      ],
    );
  });

  List<Widget> _rows(List<BridgePullRequestSummary> pulls) {
    final involvement = _filters[_Filter.involvement];
    final sort =
        _query.isNotEmpty &&
            (_sort == PullRequestSort.ready || _sort == PullRequestSort.blocked)
        ? PullRequestSort.updated
        : _sort;
    final groups = involvement == null
        ? groupPullRequests(pulls)
        : {
            involvement == 'authored'
                    ? PullRequestGroup.authored
                    : PullRequestGroup.reviewRequested:
                pulls,
          };
    return [
      for (final MapEntry(key: group, value: held) in groups.entries) ...[
        if (groups.length > 1)
          Padding(
            padding: const .fromLTRB(
              WsMetrics.space4,
              WsMetrics.space3,
              WsMetrics.space4,
              WsMetrics.space1,
            ),
            child: Text(
              group.label,
              style: smallStyle(context.ws.textMuted, WsMetrics.fwMedium),
            ),
          ),
        for (final summary in sortPullRequests(
          held,
          sort,
          size: _sizes.of,
          group: group,
        ))
          PullRequestSummaryRow(
            key: ValueKey(summary.url),
            summary: summary,
            lines: _sizes.linesOf(summary),
            onTap: () => _openPullRequest(summary),
          ),
      ],
    ];
  }

  Widget _detailView(BridgeBranchPullRequest pr) =>
      FutureBuilder<BridgePullRequestDetail?>(
        future: _detail,
        builder: (context, snapshot) {
          if (snapshot.connectionState == .done && snapshot.data == null) {
            return const PageNotice('Could not read this pull request.');
          }
          final project = _openProject!;
          return PullRequestView(
            state: widget.state,
            git: _openGit,
            environment: _openScope?.environment,
            project: (
              address: _openScope?.address,
              environment: _openScope?.environment,
              root: project,
            ),
            pr: pr,
            detail: snapshot.data,
            onRefresh: () => _refreshDetail(project, pr.number),
            diffSettings: widget.diffSettings,
          );
        },
      );
}
