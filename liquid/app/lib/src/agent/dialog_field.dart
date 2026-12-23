import 'package:flutter/material.dart';

import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class DialogField extends StatelessWidget {
  const DialogField(this.label, {super.key, this.notes = const [], this.child});

  final String label;
  final Widget? child;
  final List<String> notes;

  @override
  Widget build(BuildContext context) {
    final muted = compactStyle(context.ws.textMuted);
    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        SizedBox(
          width: 84,
          child: Padding(
            padding: const EdgeInsets.only(top: WsMetrics.space2),
            child: Text(label, style: muted),
          ),
        ),
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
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
