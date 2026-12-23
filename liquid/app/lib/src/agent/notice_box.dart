import 'package:flutter/material.dart';

import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class const NoticeBox({
  super.key,
  required final IconData icon,
  final String? title,
  final Widget? below,
  final Color? iconColor,
  final String? description,
  final List<Widget> actions = const [],
}) extends StatelessWidget {
  static Widget detail(BuildContext context, String text) =>
      Text(text, style: smallStyle(context.ws.textMuted));

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      padding: const .all(WsMetrics.space3),
      decoration: roundedBox(ws.subtle),
      child: Row(
        crossAxisAlignment: .start,
        children: [
          Icon(icon, size: 16, color: iconColor ?? ws.textFaint),
          const SizedBox(width: WsMetrics.space3),
          Expanded(
            child: Column(
              mainAxisSize: .min,
              crossAxisAlignment: .start,
              children: [
                if (title case final title?)
                  Text(title, style: compactStyle(ws.text, .w600)),
                if (description case final text?) detail(context, text),
                ?below,
              ],
            ),
          ),
          ...actions,
        ],
      ),
    );
  }
}
