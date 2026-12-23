import 'package:flutter/material.dart';

import '../rust/api/events.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class const TaskListRow({super.key, required final ItemView item})
    extends StatefulWidget {
  @override
  State<TaskListRow> createState() => _TaskListRowState();
}

class _TaskListRowState() extends State<TaskListRow> {
  var _open = false;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return ValueListenableBuilder(
      valueListenable: widget.item.steps,
      builder: (context, steps, _) => Container(
        decoration: roundedBox(ws.subtle),
        padding: .only(bottom: _open ? WsMetrics.space2 : 0),
        child: Column(
          crossAxisAlignment: .stretch,
          children: [
            GestureDetector(
              behavior: .opaque,
              onTap: () => setState(() => _open = !_open),
              child: SizedBox(
                height: 32,
                child: Padding(
                  padding: const .symmetric(horizontal: WsMetrics.space4),
                  child: Row(
                    children: [
                      Icon(LucideIcons.listTodo, size: 14, color: ws.textFaint),
                      const SizedBox(width: WsMetrics.space3),
                      Expanded(
                        child: Text(
                          taskSummary(steps),
                          maxLines: 1,
                          overflow: .ellipsis,
                          style: compactStyle(ws.textMuted),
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

class const _StepRow({required final BridgeTaskStep step})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final (icon, color, word) = switch (step.status) {
      .completed => (LucideIcons.check, ws.success, 'Completed'),
      .running => (LucideIcons.loader, ws.accent, 'Running'),
      .pending => (LucideIcons.circle, ws.textFaint, 'Pending'),
    };
    final small = smallStyle(ws.textFaint);
    return Container(
      height: 28,
      margin: const .symmetric(horizontal: WsMetrics.space1),
      padding: const .symmetric(horizontal: WsMetrics.space3),
      child: Row(
        children: [
          Icon(icon, size: 14, color: color),
          const SizedBox(width: WsMetrics.space3),
          Expanded(
            child: Text(
              step.text,
              maxLines: 1,
              overflow: .ellipsis,
              style: compactStyle(ws.text),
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
  final done = steps.where((step) => step.status == .completed).length;
  final current =
      steps.where((step) => step.status == .running).firstOrNull ??
      steps.where((step) => step.status == .pending).firstOrNull;
  final head = 'Tasks $done/${steps.length}';
  return current == null ? head : '$head · ${current.text}';
}
