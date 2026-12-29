import 'package:flutter/material.dart';

import '../agent/pull_request_checks.dart';
import '../controls.dart';
import '../format.dart';
import '../rust/api/session.dart';
import '../rust/api/source.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'repository_rows.dart';

typedef RepositoryColumn = ({
  String id,
  String label,
  double width,
  bool sortable,
});

RepositoryColumn _column(
  String id,
  String label,
  double width, {
  bool sortable = false,
}) => (id: id, label: label, width: width, sortable: sortable);

List<RepositoryColumn> columnsOf(
  BridgeSourceList list, {
  bool several = false,
  bool mixed = false,
}) => switch (list) {
  .pullRequests => [
    _column('title', 'Title', 0, sortable: true),
    _column('number', '#', 64, sortable: true),
    _column('status', 'Status', 160),
    _column('author', 'Author', 120, sortable: true),
    if (several) _column('project', 'Project', 140),
    _column('changes', 'Changes', 110),
    _column('review', 'Review', 150),
    _column('checks', 'Checks', 120),
    _column('updated', 'Updated', 96),
    _column('thread', 'Thread', 160),
    _column('branch', 'Branch', 160),
    _column('labels', 'Labels', 160),
    _column('created', 'Created', 96),
  ],
  .issues => [
    _column('title', 'Title', 0, sortable: true),
    _column('number', '#', 72, sortable: true),
    if (mixed) _column('status', 'Status', 110),
    if (several) _column('project', 'Project', 140),
    _column('labels', 'Labels', 160),
    _column('assignees', 'Assignees', 140),
    _column('author', 'Author', 120, sortable: true),
    _column('comments', 'Comments', 80),
    _column('updated', 'Updated', 96),
    _column('threads', 'Threads', 160),
    _column('created', 'Created', 96),
    _column('closed', 'Closed', 96),
  ],
  .branches => [
    _column('title', 'Branch', 0, sortable: true),
    _column('checks', 'Checks', 120),
    _column('pull request', 'Pull request', 200),
    _column('thread', 'Thread', 160),
  ],
};

int _latestFirst(String at) =>
    -(DateTime.tryParse(at)?.millisecondsSinceEpoch ?? 0);

int compareRows(String column, RepositoryRow a, RepositoryRow b) {
  Comparable<dynamic> value(RepositoryRow row) => switch ((row, column)) {
    (_, 'number') => numberOf(row) ?? 0,
    (IssueRow(:final summary), 'updated') => _latestFirst(summary.updated),
    (IssueRow(:final summary), 'created') => _latestFirst(summary.created),
    (PullRequestRow pr, 'author') => pr.summary.author ?? '',
    (IssueRow issue, 'author') => issue.summary.author ?? '',
    (_, _) => row.title.toLowerCase(),
  };
  return value(a).compareTo(value(b));
}

String? threadTitleOf(
  RepositoryRow row,
  List<BridgeHostThread> threads, {
  required bool several,
}) {
  for (final listed in threads) {
    if (several && listed.root != row.target.project) continue;
    final thread = listed.thread;
    final matches = switch (row) {
      PullRequestRow pr =>
        thread.pullRequest?.number == pr.summary.number ||
            thread.branch == pr.summary.head,
      RemoteBranchRow branch => thread.branch == branch.branch.name,
      IssueRow() => false,
    };
    if (matches) return thread.title;
  }
  return null;
}

Widget repositoryCell(
  BuildContext context,
  RepositoryRow row,
  String column, {
  required List<BridgeHostThread> threads,
  required bool several,
  required List<IssueThread> Function(IssueRow issue) issueThreads,
  required DateTime now,
  LineCount? lines,
  bool tagged = false,
}) {
  final ws = context.ws;
  final muted = compactStyle(ws.textMuted);
  Widget text(String value, [TextStyle? style]) =>
      OneLine(value, style ?? muted);
  Widget glyph(IconData icon, Color color, String label) => Row(
    mainAxisSize: .min,
    spacing: WsMetrics.space1,
    children: [
      SmallIcon(icon, color),
      Flexible(child: text(label, compactStyle(color))),
    ],
  );
  final faint = ws.textFaint;

  return switch ((row, column)) {
    (_, 'title') => Row(
      spacing: WsMetrics.space2,
      children: [
        _mark(ws, row),
        Flexible(child: text(row.title, uiStyle(ws.text))),
        if (tagged)
          for (final label in _labelsOf(row).take(1)) _tag(ws, label),
        if (row case RemoteBranchRow(:final branch) when branch.default_)
          _tag(ws, 'Default'),
      ],
    ),
    (PullRequestRow pr, 'number') => text('#${pr.summary.number}'),
    (PullRequestRow pr, 'author') => text(pr.summary.author ?? '—'),
    (_, 'project') => text(projectNameOf(row)),
    (PullRequestRow(), 'changes') =>
      lines == null
          ? text('—', compactStyle(faint))
          : Row(
              mainAxisSize: .min,
              spacing: WsMetrics.space1,
              children: [
                Text('+${lines.added}', style: compactStyle(ws.success)),
                Text('−${lines.removed}', style: compactStyle(ws.danger)),
              ],
            ),
    (PullRequestRow pr, 'status') => switch (pullRequestStatus(
      pr.summary,
      ws,
    )) {
      final status? => glyph(status.icon, status.tone, status.label),
      null => text('—'),
    },
    (PullRequestRow pr, 'review') => switch ((
      pr.summary.reviewDecision,
      reviewDecisionLabel(pr.summary.reviewDecision),
    )) {
      ('approved', final label) => glyph(LucideIcons.check, ws.success, label),
      ('changes-requested', final label) => glyph(
        LucideIcons.x,
        ws.danger,
        label,
      ),
      ('review-required', final label) => glyph(
        LucideIcons.eye,
        ws.warning,
        label,
      ),
      (_, final label) => text(label),
    },
    (PullRequestRow pr, 'checks') => _checks(ws, pr.summary.checksState),
    (PullRequestRow pr, 'branch') => text(pr.summary.head),
    (PullRequestRow pr, 'labels') => text(pr.summary.labels.join(', ')),
    (PullRequestRow pr, 'created') => text(_age(pr.summary.created, now)),
    (PullRequestRow pr, 'updated') => text(_age(pr.summary.updated, now)),
    (PullRequestRow pr, 'thread') => text(
      threadTitleOf(pr, threads, several: several) ?? '—',
      compactStyle(faint),
    ),
    (IssueRow issue, 'number') => text(issue.summary.displayKey),
    (IssueRow issue, 'status') => text(issue.summary.stateName),
    (IssueRow issue, 'labels') => text(issue.summary.labels.join(', ')),
    (IssueRow issue, 'assignees') => text(issue.summary.assignees.join(', ')),
    (IssueRow issue, 'author') => text(issue.summary.author ?? '—'),
    (IssueRow issue, 'comments') => text('${issue.summary.comments}'),
    (IssueRow issue, 'updated') => text(_age(issue.summary.updated, now)),
    (IssueRow issue, 'created') => text(_age(issue.summary.created, now)),
    (IssueRow issue, 'closed') => text(_age(issue.summary.closed, now)),
    (IssueRow issue, 'threads') => switch (issueThreads(issue)) {
      final linked when linked.isEmpty => text('—'),
      final linked => text(linked.map((thread) => thread.title).join(', ')),
    },
    (RemoteBranchRow branch, 'checks') => _checks(
      ws,
      branch.branch.pullRequest?.checksState,
    ),
    (RemoteBranchRow branch, 'pull request') => text(
      switch (branch.branch.pullRequest) {
        final pr? => '#${pr.number} ${pr.title}',
        null => '—',
      },
    ),
    (RemoteBranchRow branch, 'thread') => text(
      threadTitleOf(branch, threads, several: several) ?? '—',
      compactStyle(faint),
    ),
    _ => const SizedBox.shrink(),
  };
}

String projectNameOf(RepositoryRow row) => switch (row) {
  PullRequestRow(:final summary) =>
    summary.project?.split(RegExp(r'[/\\]')).last ?? summary.repository,
  IssueRow(:final summary) => summary.projectTitle,
  RemoteBranchRow() => '—',
};

List<String> _labelsOf(RepositoryRow row) => switch (row) {
  PullRequestRow(:final summary) => summary.labels,
  IssueRow(:final summary) => summary.labels,
  RemoteBranchRow() => const [],
};

Widget _tag(WsPalette ws, String label) => Container(
  constraints: const BoxConstraints(maxWidth: 96),
  padding: const .symmetric(horizontal: WsMetrics.space2),
  decoration: roundedBox(ws.subtle),
  child: OneLine(label, smallStyle(ws.textMuted)),
);

Widget _mark(WsPalette ws, RepositoryRow row) {
  final (icon, tone) = switch (row) {
    PullRequestRow(:final summary) => switch (pullRequestPresentation(
      summary.state,
      summary.draft,
      ws,
    )) {
      final shown => (shown.icon, shown.tone),
    },
    IssueRow(:final summary) => (
      LucideIcons.circleDot,
      summary.state == 'open' ? ws.success : ws.textMuted,
    ),
    RemoteBranchRow() => (LucideIcons.gitBranch, ws.textMuted),
  };
  return ExcludeSemantics(child: SmallIcon(icon, tone));
}

Widget _checks(WsPalette ws, String? state) {
  if (state == null) {
    return Text('—', style: TextStyle(color: ws.textFaint));
  }
  final (icon, color) = rollupIcon(state, ws);
  final label = switch (state) {
    'passing' => 'Passing',
    'failing' => 'Failing',
    _ => 'Pending',
  };
  return Row(
    mainAxisSize: .min,
    spacing: WsMetrics.space1,
    children: [
      SmallIcon(icon, color),
      Text(label, style: compactStyle(color)),
    ],
  );
}

String _age(String? iso, DateTime now) {
  final at = iso == null ? null : DateTime.tryParse(iso);
  if (at == null) return '—';
  return formatAgo(at.millisecondsSinceEpoch, now);
}

String spokenAgo(DateTime at, DateTime now) {
  final ago = now.difference(at);
  return switch (ago) {
    < const Duration(minutes: 1) => 'just now',
    < const Duration(hours: 1) => '${plural(ago.inMinutes, 'minute')} ago',
    < const Duration(days: 1) => '${plural(ago.inHours, 'hour')} ago',
    _ => '${plural(ago.inDays, 'day')} ago',
  };
}

String? _spokenUpdate(String? iso, DateTime now) {
  final at = iso == null ? null : DateTime.tryParse(iso);
  return at == null ? null : 'updated ${spokenAgo(at, now)}';
}

String spokenRow(RepositoryRow row, DateTime now) => switch (row) {
  PullRequestRow(:final summary) => [
    'Pull request ${summary.number}',
    summary.title,
    summary.draft ? 'draft' : summary.state,
    if (summary.reviewRequested == true)
      'review requested from you'
    else
      ?switch (summary.reviewDecision) {
        'approved' || 'changes-requested' || 'review-required' =>
          reviewDecisionLabel(summary.reviewDecision).toLowerCase(),
        _ => null,
      },
    ?switch (summary.checksState) {
      final state? => 'checks $state',
      null => null,
    },
    ?(summary.author == null ? null : 'by ${summary.author}'),
    ?_spokenUpdate(summary.updated, now),
  ].join(', '),
  IssueRow(:final summary) => [
    'Issue ${summary.displayKey}',
    summary.title,
    summary.stateName,
    ?(summary.author == null ? null : 'by ${summary.author}'),
    ?_spokenUpdate(summary.updated, now),
  ].join(', '),
  RemoteBranchRow(:final branch) => [
    'Branch ${branch.shown}',
    if (branch.default_) 'default',
    ?switch (branch.pullRequest) {
      final pr? => 'pull request ${pr.number}',
      null => null,
    },
  ].join(', '),
};
