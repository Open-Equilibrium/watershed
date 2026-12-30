import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../rust/third_party/meta_harness_core/thread_signals.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

String issueLine(LinkedIssue issue) =>
    'Issue ${issue.displayKey}: ${issue.title}';

String terminalLine(int count) =>
    '${plural(count, 'terminal process', 'terminal processes')} running';

class const LinkedIssueMark({
  super.key,
  required final List<LinkedIssue> issues,
}) extends StatelessWidget {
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

List<Widget> workMarks(BuildContext context, Signals signals) => [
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

class const _Mark({
  required final IconData icon,
  required final String label,
  required final Color color,
  final String? text,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Tooltip(
    message: label,
    child: Row(
      mainAxisSize: .min,
      spacing: WsMetrics.space1,
      children: [
        SmallIcon(icon, color),
        if (text case final text?)
          ExcludeSemantics(
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 64),
              child: OneLine(text, smallStyle(color)),
            ),
          ),
      ],
    ),
  );
}
