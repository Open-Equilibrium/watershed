import 'package:flutter/material.dart';

import '../rust/api/events.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class TaskListRow extends StatefulWidget {
  const TaskListRow({super.key, required this.item});

  final ItemView item;

  @override
  State<TaskListRow> createState() => _TaskListRowState();
}

class _TaskListRowState extends State<TaskListRow> {
  var _open = false;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return ValueListenableBuilder(
      valueListenable: widget.item.steps,
      builder: (context, steps, _) => Container(
        decoration: BoxDecoration(
          color: ws.subtle,
          borderRadius: BorderRadius.circular(WsMetrics.radius),
        ),
        padding: EdgeInsets.only(bottom: _open ? WsMetrics.space2 : 0),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: () => setState(() => _open = !_open),
              child: SizedBox(
                height: 32,
                child: Padding(
                  padding: const EdgeInsets.symmetric(
                    horizontal: WsMetrics.space4,
                  ),
                  child: Row(
                    children: [
                      Icon(LucideIcons.listTodo, size: 14, color: ws.textFaint),
                      const SizedBox(width: WsMetrics.space3),
                      Expanded(
                        child: Text(
                          taskSummary(steps),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            color: ws.textMuted,
                            fontSize: WsMetrics.fsCompact,
                          ),
                        ),
                      ),
                      Icon(
                        _open ? LucideIcons.chevronUp : LucideIcons.chevronDown,
                        size: 14,
                        color: ws.textFaint,
                      ),
                    ],
                  ),
                ),
              ),
            ),
            if (_open)
              for (final step in steps) _StepRow(step: step),
          ],
        ),
      ),
    );
  }
}

class _StepRow extends StatelessWidget {
  const _StepRow({required this.step});

  final BridgeTaskStep step;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final (icon, color, word) = switch (step.status) {
      BridgeStepStatus.completed => (
        LucideIcons.check,
        ws.success,
        'Completed',
      ),
      BridgeStepStatus.running => (LucideIcons.loader, ws.accent, 'Running'),
      BridgeStepStatus.pending => (LucideIcons.circle, ws.textFaint, 'Pending'),
    };
    final small = TextStyle(color: ws.textFaint, fontSize: WsMetrics.fsSmall);
    return Container(
      height: 28,
      margin: const EdgeInsets.symmetric(horizontal: WsMetrics.space1),
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
      child: Row(
        children: [
          Icon(icon, size: 14, color: color),
          const SizedBox(width: WsMetrics.space3),
          Expanded(
            child: Text(
              step.text,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(color: ws.text, fontSize: WsMetrics.fsCompact),
            ),
          ),
          const SizedBox(width: WsMetrics.space4),
          Text(word, style: small),
        ],
      ),
    );
  }
}

String taskSummary(List<BridgeTaskStep> steps) {
  final done = steps
      .where((step) => step.status == BridgeStepStatus.completed)
      .length;
  final current =
      steps
          .where((step) => step.status == BridgeStepStatus.running)
          .firstOrNull ??
      steps
          .where((step) => step.status == BridgeStepStatus.pending)
          .firstOrNull;
  final head = 'Tasks $done/${steps.length}';
  return current == null ? head : '$head · ${current.text}';
}
