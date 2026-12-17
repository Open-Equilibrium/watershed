import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../diff/diff_settings.dart';
import '../format.dart';
import '../rust/api/git.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'git_scope_notice.dart';
import 'pull_request_checks.dart';
import 'pull_request_tab.dart';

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

class _PullRequestsPageState extends State<PullRequestsPage> {
  String _state = 'open';
  String _involvement = 'all';
  String _draft = 'all';
  String _review = 'all';
  String _checks = 'all';
  String _query = '';
  Timer? _search;
  late final _pages = widget.state.gitPages();
  late Future<BridgePullRequestListing?> _listing = _read();
  GitScope? _scope;
  BridgeBranchPullRequest? _open;
  String? _openProject;
  late GitBackend _openGit;
  Future<BridgePullRequestDetail?>? _detail;

  @override
  void dispose() {
    _search?.cancel();
    _pages.close();
    super.dispose();
  }

  String? _choice(String value) => value == 'all' ? null : value;

  Future<BridgePullRequestListing?> _read() async {
    final scope = _scope = await _pages.scope();
    if (scope == null || !mounted) {
      return const BridgePullRequestListing(pullRequests: [], problems: []);
    }
    try {
      return await _pages
          .checkout(scope)
          .pullRequests(
            BridgePullRequestFilter(
              state: _state,
              involvement: _involvement,
              draft: _choice(_draft),
              review: _choice(_review),
              checks: _choice(_checks),
              query: _query.isEmpty ? null : _query,
              projects: scope.projects,
            ),
          );
    } on Object catch (error) {
      widget.state.notify(
        NoticeLevel.error,
        'Could not list pull requests. $error',
      );
      return null;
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
        NoticeLevel.error,
        'T3 no longer knows the project of pull request #${summary.number}.',
      );
      return;
    }
    setState(() {
      _openProject = project;
      _openGit = _pages.checkout(scope, project);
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

  Future<BridgePullRequestDetail?> _readDetail(int number) => _openGit
      .pullRequest(number)
      .then<BridgePullRequestDetail?>(
        (detail) => detail,
        onError: (Object error) {
          widget.state.notify(
            NoticeLevel.error,
            'Could not read this pull request. $error',
          );
          return null;
        },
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
    final ws = context.ws;
    final open = _open;
    return ColoredBox(
      color: ws.card,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Container(
            height: 38,
            padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
            decoration: BoxDecoration(
              border: Border(bottom: BorderSide(color: ws.border)),
            ),
            child: Row(
              spacing: WsMetrics.space2,
              children: [
                if (open != null)
                  LiquidIconButton(
                    icon: LucideIcons.arrowLeft,
                    tooltip: 'Back to the list',
                    onPressed: () => setState(() => _open = null),
                  ),
                Text(
                  'Pull requests',
                  style: TextStyle(
                    fontWeight: WsMetrics.fwMedium,
                    color: ws.text,
                  ),
                ),
                const Spacer(),
                LiquidIconButton(
                  icon: LucideIcons.x,
                  tooltip: 'Close',
                  onPressed: widget.onClose,
                ),
              ],
            ),
          ),
          if (open == null)
            Padding(
              padding: const EdgeInsets.all(WsMetrics.space4),
              child: Wrap(
                spacing: WsMetrics.space2,
                runSpacing: WsMetrics.space2,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  Segments<String>(
                    options: const [
                      ('all', 'All'),
                      ('open', 'Open'),
                      ('closed', 'Closed'),
                      ('merged', 'Merged'),
                    ],
                    selected: _state,
                    onSelect: (value) {
                      _state = value;
                      _reload();
                    },
                  ),
                  Segments<String>(
                    options: const [
                      ('all', 'All'),
                      ('reviewing', 'Reviewing'),
                      ('authored', 'Authored'),
                    ],
                    selected: _involvement,
                    onSelect: (value) {
                      _involvement = value;
                      _reload();
                    },
                  ),
                  Segments<String>(
                    options: const [
                      ('all', 'All'),
                      ('only', 'Drafts only'),
                      ('hide', 'Hide drafts'),
                    ],
                    selected: _draft,
                    onSelect: (value) {
                      _draft = value;
                      _reload();
                    },
                  ),
                  Segments<String>(
                    options: const [
                      ('all', 'All'),
                      ('approved', 'Approved'),
                      ('changes-requested', 'Changes requested'),
                      ('review-required', 'Review required'),
                      ('none', 'No reviews'),
                    ],
                    dense: true,
                    selected: _review,
                    onSelect: (value) {
                      _review = value;
                      _reload();
                    },
                  ),
                  Segments<String>(
                    options: const [
                      ('all', 'All'),
                      ('passing', 'Passing'),
                      ('failing', 'Failing'),
                    ],
                    selected: _checks,
                    onSelect: (value) {
                      _checks = value;
                      _reload();
                    },
                  ),
                  SizedBox(
                    width: 220,
                    child: TextField(
                      key: const Key('pull requests search'),
                      onChanged: (text) {
                        _search?.cancel();
                        _search = Timer(const Duration(milliseconds: 300), () {
                          if (!mounted) return;
                          _query = text.trim();
                          _reload();
                        });
                      },
                      style: TextStyle(
                        fontSize: WsMetrics.fsProse,
                        color: ws.text,
                      ),
                      decoration: InputDecoration.collapsed(
                        hintText: 'Search pull requests…',
                        hintStyle: TextStyle(color: ws.textFaint),
                      ),
                    ),
                  ),
                ],
              ),
            ),
          Expanded(
            child: open == null ? _list(context) : _detailView(context, open),
          ),
        ],
      ),
    );
  }

  Widget _list(BuildContext context) =>
      FutureBuilder<BridgePullRequestListing?>(
        future: _listing,
        builder: (context, snapshot) {
          if (snapshot.connectionState != ConnectionState.done) {
            return const _Notice('Loading…');
          }
          final listed = snapshot.data;
          if (listed == null) {
            return const _Notice('Could not list pull requests.');
          }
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
          final unfiltered =
              _query.isEmpty &&
              _state == 'open' &&
              _involvement == 'all' &&
              _draft == 'all' &&
              _review == 'all' &&
              _checks == 'all';
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              for (final problem in listed.problems) _Problem(problem),
              Expanded(
                child: pulls.isEmpty
                    ? _Notice(
                        unfiltered ? 'No pull requests yet.' : 'No results',
                      )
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
        },
      );

  Widget _detailView(BuildContext context, BridgeBranchPullRequest pr) =>
      FutureBuilder<BridgePullRequestDetail?>(
        future: _detail,
        builder: (context, snapshot) {
          if (snapshot.connectionState == ConnectionState.done &&
              snapshot.data == null) {
            return const _Notice('Could not read this pull request.');
          }
          final project = _openProject!;
          return PullRequestView(
            state: widget.state,
            git: _openGit,
            project: project,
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
    final updated = DateTime.tryParse(summary.updated);
    final checks = summary.checksState;
    return InkWell(
      onTap: onTap,
      hoverColor: ws.hover,
      child: Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: WsMetrics.space4,
          vertical: WsMetrics.space2,
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              spacing: WsMetrics.space2,
              children: [
                Icon(presentation.icon, size: 16, color: presentation.tone),
                Expanded(
                  child: Text(
                    summary.title,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: WsMetrics.fsCompact,
                      fontWeight: WsMetrics.fwMedium,
                      color: ws.text,
                    ),
                  ),
                ),
                if (checks case final checks?)
                  if (rollupIcon(checks, ws) case (
                    final IconData icon,
                    final Color tone,
                  ))
                    Icon(icon, size: 14, color: tone),
              ],
            ),
            Padding(
              padding: const EdgeInsets.only(left: 24),
              child: Text(
                [
                  '#${summary.number}',
                  ?summary.author,
                  '${summary.head} → ${summary.base}',
                  if (updated != null)
                    formatAgo(updated.millisecondsSinceEpoch, DateTime.now()),
                ].join(' · '),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: WsMetrics.fsSmall,
                  color: ws.textMuted,
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _Notice extends StatelessWidget {
  const _Notice(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Center(
    child: Padding(
      padding: const EdgeInsets.all(WsMetrics.space4),
      child: Text(text, style: TextStyle(color: context.ws.textMuted)),
    ),
  );
}

class _Problem extends StatelessWidget {
  const _Problem(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(
      horizontal: WsMetrics.space4,
      vertical: WsMetrics.space2,
    ),
    child: Text(
      text,
      style: TextStyle(
        fontSize: WsMetrics.fsSmall,
        color: context.ws.textMuted,
      ),
    ),
  );
}
