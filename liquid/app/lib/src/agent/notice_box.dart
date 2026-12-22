import 'package:flutter/material.dart';

import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class NoticeBox extends StatelessWidget {
  const NoticeBox({
    super.key,
    required this.icon,
    required this.title,
    this.iconColor,
    this.description,
    this.body,
    this.actions = const [],
  });

  final IconData icon;
  final Color? iconColor;
  final String title;
  final String? description;
  final Widget? body;
  final List<Widget> actions;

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
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(title, style: compactStyle(ws.text, FontWeight.w600)),
                if (description case final text?)
                  Text(text, style: smallStyle(ws.textMuted)),
                ?body,
              ],
            ),
          ),
          ...actions,
        ],
      ),
    );
  }
}
