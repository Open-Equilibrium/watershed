import 'package:flutter/material.dart';

import '../agent/pull_request_checks.dart';
import '../format.dart';
import '../rust/api/git.dart';
import '../rust/api/session.dart';
import '../rust/api/source.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'repository_rows.dart';

/// A column of one list: its id, header label, width (0 takes the rest) and
/// whether it can order the loaded rows.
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

/// The columns T3 Code lists per tab; a View tab hides some of them.
List<RepositoryColumn> columnsOf(BridgeSourceList list) => switch (list) {
  BridgeSourceList.pullRequests => [
    _column('title', 'Title', 0, sortable: true),
    _column('number', '#', 64, sortable: true),
    _column('author', 'Author', 120, sortable: true),
    _column('review', 'Review', 150),
    _column('checks', 'Checks', 120),
    _column('updated', 'Updated', 96),
    _column('thread', 'Thread', 160),
    _column('branch', 'Branch', 160),
    _column('labels', 'Labels', 160),
    _column('created', 'Created', 96),
  ],
  BridgeSourceList.issues => [
    _column('title', 'Title', 0, sortable: true),
    _column('number', '#', 72, sortable: true),
    _column('labels', 'Labels', 160),
    _column('assignees', 'Assignees', 140),
    _column('author', 'Author', 120, sortable: true),
    _column('comments', 'Comments', 80),
    _column('updated', 'Updated', 96),
    _column('threads', 'Threads', 160),
    _column('created', 'Created', 96),
    _column('closed', 'Closed', 96),
  ],
  BridgeSourceList.branches => [
    _column('title', 'Branch', 0, sortable: true),
    _column('checks', 'Checks', 120),
    _column('pull request', 'Pull request', 200),
    _column('thread', 'Thread', 160),
  ],
};

/// Orders loaded rows by [column]; the default keeps GitHub's own order.
int compareRows(String column, RepositoryRow a, RepositoryRow b) {
  Comparable<dynamic> value(RepositoryRow row) => switch ((row, column)) {
    (PullRequestRow pr, 'number') => pr.summary.number,
    (PullRequestRow pr, 'author') => pr.summary.author ?? '',
    (IssueRow issue, 'number') => issue.summary.displayKey,
    (IssueRow issue, 'author') => issue.summary.author ?? '',
    (_, _) => row.title.toLowerCase(),
  };
  return value(a).compareTo(value(b));
}

/// The Thread a row belongs to: a thread on its pull request or branch.
String? threadTitleOf(RepositoryRow row, List<BridgeHostThread> threads) {
  for (final listed in threads) {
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
  required List<BridgeIssueThread> Function(IssueRow issue) issueThreads,
  required DateTime now,
}) {
  final ws = context.ws;
  final muted = TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsCompact);
  Widget text(String value, [TextStyle? style]) => Text(
    value,
    maxLines: 1,
    overflow: TextOverflow.ellipsis,
    style: style ?? muted,
  );
  Widget glyph(IconData icon, Color color, String label) => Row(
    mainAxisSize: MainAxisSize.min,
    spacing: WsMetrics.space1,
    children: [
      Icon(icon, size: WsMetrics.iconSm, color: color),
      text(label, TextStyle(color: color, fontSize: WsMetrics.fsCompact)),
    ],
  );
  final faint = ws.textFaint;

  return switch ((row, column)) {
    (_, 'title') => Row(
      spacing: WsMetrics.space2,
      children: [
        Flexible(
          child: text(
            row.title,
            TextStyle(color: ws.text, fontSize: WsMetrics.fsUi),
          ),
        ),
        if (row case RemoteBranchRow(:final branch) when branch.default_)
          Container(
            padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
            decoration: BoxDecoration(
              color: ws.subtle,
              borderRadius: BorderRadius.circular(WsMetrics.radius),
            ),
            child: text('Default'),
          ),
      ],
    ),
    (PullRequestRow pr, 'number') => text('#${pr.summary.number}'),
    (PullRequestRow pr, 'author') => text(pr.summary.author ?? '—'),
    (PullRequestRow pr, 'review') => switch (pr.summary.reviewDecision) {
      'approved' => glyph(LucideIcons.check, ws.success, 'Approved'),
      'changes-requested' => glyph(
        LucideIcons.x,
        ws.danger,
        'Changes requested',
      ),
      'review-required' => glyph(
        LucideIcons.eye,
        ws.warning,
        'Review required',
      ),
      _ => text('No reviews'),
    },
    (PullRequestRow pr, 'checks') => _checks(ws, pr.summary.checksState),
    (PullRequestRow pr, 'branch') => text(pr.summary.head),
    (PullRequestRow pr, 'labels') => text(
      (pr.summary.labels ?? const []).join(', '),
    ),
    (PullRequestRow pr, 'created') => text(_age(pr.summary.created, now)),
    (PullRequestRow pr, 'updated') => text(_age(pr.summary.updated, now)),
    (PullRequestRow pr, 'thread') => text(
      threadTitleOf(pr, threads) ?? '—',
      TextStyle(color: faint, fontSize: WsMetrics.fsCompact),
    ),
    (IssueRow issue, 'number') => text(issue.summary.displayKey),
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
      threadTitleOf(branch, threads) ?? '—',
      TextStyle(color: faint, fontSize: WsMetrics.fsCompact),
    ),
    _ => const SizedBox.shrink(),
  };
}

Widget _checks(WsPalette ws, String? state) {
  if (state == null) {
    return Text('—', style: TextStyle(color: ws.textFaint));
  }
  final (icon, color) = checkIcon(switch (state) {
    'passing' => 'success',
    'failing' => 'failure',
    _ => 'pending',
  }, ws);
  final label = switch (state) {
    'passing' => 'Passing',
    'failing' => 'Failing',
    _ => 'Pending',
  };
  return Row(
    mainAxisSize: MainAxisSize.min,
    spacing: WsMetrics.space1,
    children: [
      Icon(icon, size: WsMetrics.iconSm, color: color),
      Text(
        label,
        style: TextStyle(color: color, fontSize: WsMetrics.fsCompact),
      ),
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
        'approved' => 'approved',
        'changes-requested' => 'changes requested',
        'review-required' => 'review required',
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
    summary.state,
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
