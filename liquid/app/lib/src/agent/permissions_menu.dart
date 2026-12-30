import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class const StartChip({
  super.key,
  required final IconData icon,
  required final String label,
  final bool menu = false,
  final bool bare = false,
  final bool iconOnly = false,
  final IconData? trailing,
  final Widget? leading,
  final Widget? suffix,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final gap = bare ? WsMetrics.space2 : WsMetrics.space1;
    final end = trailing ?? (menu ? LucideIcons.chevronDown : null);
    return Container(
      height: WsMetrics.sizeButton,
      padding: const .symmetric(horizontal: WsMetrics.space3),
      decoration: bare ? null : roundedBox(null, border: ws.borderStrong),
      child: Row(
        mainAxisSize: .min,
        spacing: gap,
        children: [
          leading ??
              Icon(
                icon,
                size: bare ? WsMetrics.iconMd : 13,
                color: ws.textMuted,
              ),
          if (!iconOnly)
            Flexible(child: OneLine(label, compactStyle(ws.textMuted))),
          ?suffix,
          if (end != null)
            Icon(end, size: bare ? WsMetrics.iconSm : 13, color: ws.textFaint),
        ],
      ),
    );
  }
}
