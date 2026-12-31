import 'package:flutter/material.dart';

import 'theme/theme.dart';
import 'theme/tokens.g.dart';

class const Ticked({
  super.key,
  required final bool on,
  required final ValueChanged<bool>? onChanged,
  required final String label,
  final String? note,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final onChanged = this.onChanged;
    return MergeSemantics(
      child: InkWell(
        canRequestFocus: false,
        borderRadius: .circular(WsMetrics.radius),
        onTap: onChanged == null ? null : () => onChanged(!on),
        child: Row(
          crossAxisAlignment: note == null ? .center : .start,
          mainAxisSize: .min,
          children: [
            Checkbox(
              value: on,
              onChanged: onChanged == null
                  ? null
                  : (on) => onChanged(on ?? false),
            ),
            Flexible(
              child: Column(
                crossAxisAlignment: .start,
                children: [
                  Text(label),
                  if (note case final note?)
                    Text(note, style: compactStyle(context.ws.textMuted)),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
