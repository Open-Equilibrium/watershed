import 'package:flutter/material.dart';

import '../controls.dart';
import '../diff/diff_settings.dart';
import '../rust/api/git.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/theme.dart';
import 'failures.dart';
import 'git_list.dart';
import 'git_scope_notice.dart';
import 'page_notice.dart';
import 'pull_request_checks.dart';
import 'pull_request_tab.dart';

enum _Filter {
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
  ], 'all');

  const _Filter(this.options, this.initial);
  final List<(String, String)> options;
  final String initial;
}

class PullRequestsPage extends StatefulWidget {
  const PullRequestsPage({
    super.key,
    required this.state,
    required this.onClose,
    this.diffSettings,
  });

  final SessionState state;
  final VoidCallback onClose;
  final DiffSettingsController? diffSettings;

  @override
  State<PullRequestsPage> createState() => _PullRequestsPageState();
}

class _PullRequestsPageState extends GitListState<PullRequestsPage> {
  final _filters = <_Filter, String>{};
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

  Future<BridgePullRequestListing?> _read() async {
    final scope = _scope = await pages.scope();
    if (scope == null || !mounted) {
      return const BridgePullRequestListing(pullRequests: [], problems: []);
    }
    return session.tryRead(
      pages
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
            ),
          ),
      'Could not list pull requests',
    );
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
        NoticeLevel.error,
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
    final pulls = listed.pullRequests;
    final unfiltered = _query.isEmpty && _filters.isEmpty;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final problem in listed.problems) GitProblem(problem),
        Expanded(
          child: pulls.isEmpty
              ? PageNotice(unfiltered ? 'No pull requests yet.' : 'No results')
              : ListView(
                  children: [
                    for (final summary in pulls)
                      _PullRequestRow(
                        summary: summary,
                        onTap: () => _openPullRequest(summary),
                      ),
                  ],
                ),
        ),
      ],
    );
  });

  Widget _detailView(BridgeBranchPullRequest pr) =>
      FutureBuilder<BridgePullRequestDetail?>(
        future: _detail,
        builder: (context, snapshot) {
          if (snapshot.connectionState == ConnectionState.done &&
              snapshot.data == null) {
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

class _PullRequestRow extends StatelessWidget {
  const _PullRequestRow({required this.summary, required this.onTap});

  final BridgePullRequestSummary summary;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final presentation = pullRequestPresentation(
      summary.state,
      summary.draft,
      ws,
    );
    final checks = summary.checksState;
    final check = checks == null ? null : rollupIcon(checks, ws);
    return GitSummaryRow(
      onTap: onTap,
      title: summary.title,
      updated: summary.updated,
      metadata: [
        '#${summary.number}',
        ?summary.author,
        '${summary.head} → ${summary.base}',
      ],
      icon: Icon(presentation.icon, size: 16, color: presentation.tone),
      check: check == null ? null : Icon(check.$1, size: 14, color: check.$2),
    );
  }
}
