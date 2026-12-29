import 'package:flutter/material.dart';

import '../rust/third_party/meta_harness_core.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'git_list.dart';
import 'pull_request_checks.dart';

class const PullRequestSummaryRow({
  super.key,
  required final PullRequestSummary summary,
  required final LineCount? lines,
  final String? repository,
  required final VoidCallback onTap,
}) extends StatelessWidget {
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
    final status = pullRequestStatus(summary, ws);
    return GitSummaryRow(
      onTap: onTap,
      title: summary.title,
      updated: summary.updated,
      metadata: [
        '#${summary.number}',
        ?summary.author,
        ?repository,
        '${summary.head} → ${summary.base}',
        if (lines case final lines?) '+${lines.added} −${lines.removed}',
      ],
      icon: Icon(presentation.icon, size: 16, color: presentation.tone),
      check: status != null
          ? Row(
              mainAxisSize: .min,
              spacing: WsMetrics.space1,
              children: [
                Icon(status.icon, size: 14, color: status.tone),
                Text(status.label, style: smallStyle(status.tone)),
              ],
            )
          : check == null
          ? null
          : Icon(check.$1, size: 14, color: check.$2),
    );
  }
}
