import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../controls.dart';
import '../format.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

String activityTime(String at) {
  final time = DateTime.tryParse(at)?.toLocal();
  return time == null
      ? at
      : '${DateFormat('MMM d').format(time)}, ${formatClock(time)}';
}

class const GitSummaryRow({
  super.key,
  required final VoidCallback onTap,
  required final String title,
  required final List<String> metadata,
  required final String updated,
  final Icon? icon,
  final Widget? check,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final time = DateTime.tryParse(updated);
    final heading = Text(
      title,
      maxLines: 1,
      overflow: .ellipsis,
      style: compactStyle(ws.text, WsMetrics.fwMedium),
    );
    final meta = Text(
      [
        ...metadata,
        if (time != null) formatAgo(time.millisecondsSinceEpoch, .now()),
      ].join(' · '),
      maxLines: 1,
      overflow: .ellipsis,
      style: smallStyle(ws.textMuted),
    );
    return InkButton(
      onTap: onTap,
      hoverColor: ws.hover,
      child: Padding(
        padding: const .symmetric(
          horizontal: WsMetrics.space4,
          vertical: WsMetrics.space2,
        ),
        child: Column(
          crossAxisAlignment: .start,
          children: icon == null
              ? [heading, meta]
              : [
                  Row(
                    spacing: WsMetrics.space2,
                    children: [
                      icon!,
                      Expanded(child: heading),
                      ?check,
                    ],
                  ),
                  Padding(padding: const .only(left: 24), child: meta),
                ],
        ),
      ),
    );
  }
}
