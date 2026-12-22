import 'package:flutter/material.dart';

import '../format.dart';
import '../rust/api/git.dart';
import '../rust/api/session.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

String issueLine(BridgeLinkedIssue issue) =>
    'Issue ${issue.displayKey}: ${issue.title}';

String terminalLine(int count) =>
    '${plural(count, 'terminal process', 'terminal processes')} running';

class LinkedIssueMark extends StatelessWidget {
  const LinkedIssueMark({super.key, required this.issues});

  final List<BridgeLinkedIssue> issues;

  @override
  Widget build(BuildContext context) => _Mark(
    icon: LucideIcons.circleDot,
    label: issues.length == 1
        ? issueLine(issues.first)
        : '${issues.length} linked issues',
    text: issues.length == 1
        ? issues.first.displayKey.replaceFirst('#', '')
        : '+${issues.length}',
    color: context.ws.textMuted,
  );
}

List<Widget> workMarks(BuildContext context, BridgeThreadSignals signals) => [
  if (signals.subagents > 0)
    _Mark(
      icon: LucideIcons.bot,
      label: '${plural(signals.subagents, 'subagent')} running',
      text: '${signals.subagents}',
      color: context.ws.accent,
    ),
  if (signals.terminals > 0)
    _Mark(
      icon: LucideIcons.terminal,
      label: terminalLine(signals.terminals),
      color: context.ws.accent,
    ),
];

class _Mark extends StatelessWidget {
  const _Mark({
    required this.icon,
    required this.label,
    required this.color,
    this.text,
  });

  final IconData icon;
  final String label;
  final Color color;
  final String? text;

  @override
  Widget build(BuildContext context) => Tooltip(
    message: label,
    child: Row(
      mainAxisSize: MainAxisSize.min,
      spacing: WsMetrics.space1,
      children: [
        Icon(icon, size: WsMetrics.iconSm, color: color),
        if (text case final text?)
          ExcludeSemantics(
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 64),
              child: Text(
                text,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: smallStyle(color),
              ),
            ),
          ),
      ],
    ),
  );
}
