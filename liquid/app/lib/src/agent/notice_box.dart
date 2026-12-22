import 'package:flutter/material.dart';

import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class NoticeBox extends StatelessWidget {
  const NoticeBox({
    super.key,
    required this.icon,
    this.title,
    this.below,
    this.iconColor,
    this.description,
    this.actions = const [],
  });

  final IconData icon;
  final Color? iconColor;
  final String? title;
  final Widget? below;
  final String? description;
  final List<Widget> actions;

  static Widget detail(BuildContext context, String text) =>
      Text(text, style: smallStyle(context.ws.textMuted));

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      padding: const EdgeInsets.all(WsMetrics.space3),
      decoration: roundedBox(ws.subtle),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Icon(icon, size: 16, color: iconColor ?? ws.textFaint),
          const SizedBox(width: WsMetrics.space3),
          Expanded(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                if (title case final title?)
                  Text(title, style: compactStyle(ws.text, FontWeight.w600)),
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
