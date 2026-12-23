import 'dart:io';

import 'package:flutter/material.dart';

import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../controls.dart';

class const SourceCard({
  super.key,
  required final String text,
  required final String path,
  required final VoidCallback onOpen,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final name = path.split(Platform.pathSeparator).last;
    return Container(
      key: const Key('source card'),
      padding: const .all(WsMetrics.space4),
      decoration: roundedBox(null, border: ws.border),
      child: Row(
        children: [
          Icon(LucideIcons.file, size: 22, color: ws.textFaint),
          const SizedBox(width: WsMetrics.space3),
          Expanded(
            child: Column(
              crossAxisAlignment: .start,
              children: [
                Text(name),
                Text(text, style: smallStyle(ws.textFaint)),
              ],
            ),
          ),
          SecondaryButton(label: 'Open in default app', onPressed: onOpen),
        ],
      ),
    );
  }
}
