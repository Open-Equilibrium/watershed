import 'package:flutter/material.dart';

import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class const DialogField(
  final String label, {
  super.key,
  final List<String> notes = const [],
  final Widget? child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final muted = compactStyle(context.ws.textMuted);
    return Row(
      crossAxisAlignment: .start,
      children: [
        SizedBox(
          width: 84,
          child: Padding(
            padding: const .only(top: WsMetrics.space2),
            child: Text(label, style: muted),
          ),
        ),
        Expanded(
          child: Column(
            crossAxisAlignment: .start,
            spacing: WsMetrics.space2,
            children: [
              ?child,
              for (final note in notes) Text(note, style: muted),
            ],
          ),
        ),
      ],
    );
  }
}
