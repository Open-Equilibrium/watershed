import 'package:flutter/material.dart';

import 'theme/theme.dart';
import 'theme/tokens.g.dart';

class DropHint extends StatelessWidget {
  const DropHint({super.key, required this.icon, required this.text});

  final IconData icon;
  final String text;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return IgnorePointer(
      child: Container(
        margin: const EdgeInsets.all(WsMetrics.space2),
        decoration: roundedBox(ws.card, border: ws.accent),
        child: Column(
          mainAxisAlignment: MainAxisAlignment.center,
          spacing: WsMetrics.space3,
          children: [
            Icon(icon, size: WsMetrics.iconMd, color: ws.textMuted),
            Text(text, textAlign: TextAlign.center),
          ],
        ),
      ),
    );
  }
}
