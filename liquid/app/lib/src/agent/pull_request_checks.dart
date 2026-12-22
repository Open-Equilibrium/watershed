import 'dart:async';

import 'package:flutter/material.dart';

import '../rust/api/git.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'session_menus.dart';

class PullRequestCheckRow extends StatelessWidget {
  const PullRequestCheckRow({
    super.key,
    required this.state,
    required this.check,
  });

  final SessionState state;
  final BridgePullRequestCheck check;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final (icon, tone) = checkIcon(check.status, ws);
    final url = check.url;
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 3),
      child: Row(
        spacing: 8,
        children: [
          Icon(icon, size: 14, color: tone),
          Expanded(
            child: Tooltip(
              message: check.description ?? check.name,
              child: Text(
                check.name,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: compactStyle(ws.text),
              ),
            ),
          ),
          Text(checkLabel(check), style: smallStyle(ws.textMuted)),
          if (url case final link?)
            InkWell(
              onTap: () => unawaited(openInBrowser(state, link)),
              child: Text('Details', style: smallStyle(ws.accent)),
            ),
        ],
      ),
    );
  }
}

({String label, IconData icon, Color tone}) pullRequestPresentation(
  String state,
  bool draft,
  WsPalette ws,
) {
  if (state == 'open' && draft) {
    return (
      label: 'Draft',
      icon: LucideIcons.gitPullRequestDraft,
      tone: ws.textMuted,
    );
  }
  return switch (state) {
    'open' => (
      label: 'Open',
      icon: LucideIcons.gitPullRequestArrow,
      tone: ws.success,
    ),
    'closed' => (
      label: 'Closed',
      icon: LucideIcons.gitPullRequestClosed,
      tone: ws.danger,
    ),
    _ => (label: 'Merged', icon: LucideIcons.gitMerge, tone: ws.accent),
  };
}

({String label, IconData icon, Color tone})? pullRequestStatus(
  BridgePullRequestSummary pull,
  WsPalette ws,
) {
  if (pull.state != 'open') return null;
  final checks = pull.checksState;
  ({String label, IconData icon, Color tone})? rollup(String label) {
    if (checks == null) return null;
    final (icon, tone) = rollupIcon(checks, ws);
    return (label: label, icon: icon, tone: tone);
  }

  if (checks == 'failing') return rollup('Checks failing');
  if (pull.conflicting == true) {
    return (
      label: pull.base.isEmpty
          ? 'Has conflicts'
          : 'Conflicts with ${pull.base}',
      icon: LucideIcons.triangleAlert,
      tone: ws.danger,
    );
  }
  if (pull.reviewDecision == 'changes-requested') {
    return (
      label: 'Changes requested',
      icon: LucideIcons.messagesSquare,
      tone: ws.warning,
    );
  }
  if (pull.draft) {
    return (
      label: 'Draft',
      icon: LucideIcons.gitPullRequestDraft,
      tone: ws.textMuted,
    );
  }
  if (pull.reviewRequested == true) {
    return (label: 'Your review', icon: LucideIcons.eye, tone: ws.text);
  }
  if (checks == 'pending') return rollup('Checks running');
  if (pull.reviewDecision == 'review-required') {
    return (
      label: 'Review required',
      icon: LucideIcons.eye,
      tone: ws.textMuted,
    );
  }
  if (pull.reviewDecision == 'approved') {
    return rollup('Ready to merge') ??
        (label: 'Approved', icon: LucideIcons.checkCircle, tone: ws.success);
  }
  return rollup('Checks passing');
}

(IconData, Color) rollupIcon(String checksState, WsPalette ws) =>
    switch (checksState) {
      'failing' => (LucideIcons.circleX, ws.danger),
      'pending' => (LucideIcons.circleDot, ws.warning),
      _ => (LucideIcons.checkCircle, ws.success),
    };

const reviewDecisions = [
  ('approved', 'Approved'),
  ('changes-requested', 'Changes requested'),
  ('review-required', 'Review required'),
  ('none', 'No reviews'),
];

String reviewDecisionLabel(String? decision) =>
    reviewDecisions.where((known) => known.$1 == decision).firstOrNull?.$2 ??
    reviewDecisions.last.$2;

String rollupLabel(String checksState) => switch (checksState) {
  'failing' => 'Some checks were not successful',
  'pending' => 'Some checks haven’t completed yet',
  _ => 'All checks have passed',
};

(IconData, Color) checkIcon(String status, WsPalette ws) => switch (status) {
  'pending' => (LucideIcons.loader, ws.warning),
  'action-required' => (LucideIcons.circleDot, ws.warning),
  'success' => (LucideIcons.checkCircle, ws.success),
  'failure' || 'cancelled' => (LucideIcons.circleX, ws.danger),
  'skipped' => (LucideIcons.circleSlash, ws.textFaint),
  _ => (LucideIcons.circleDashed, ws.textFaint),
};

String checkLabel(BridgePullRequestCheck check) {
  if (check.status == 'action-required' &&
      RegExp(r'/actions/runs/\d+(/|$)').hasMatch(check.url ?? '')) {
    return 'Awaiting approval';
  }
  return switch (check.status) {
    'pending' => 'Running',
    'action-required' => 'Awaiting action',
    'success' => 'Passed',
    'failure' => 'Failed',
    'cancelled' => 'Cancelled',
    'skipped' => 'Skipped',
    _ => 'Neutral',
  };
}
