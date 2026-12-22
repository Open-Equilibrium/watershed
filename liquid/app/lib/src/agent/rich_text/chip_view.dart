import 'package:flutter/material.dart';

import '../../editing/line_list.dart';
import '../../theme/icons.dart';
import '../../theme/theme.dart';
import '../../theme/tokens.g.dart';
import '../file_tree.dart';

class MentionChip extends StatelessWidget {
  MentionChip.file(String path, {super.key, this.onOpen})
    : icon = const _ChipIcon(LucideIcons.file),
      label = baseName(
        path.endsWith('/') ? path.substring(0, path.length - 1) : path,
      ),
      tip = path;

  const MentionChip.skill(this.label, {super.key, required this.tip})
    : icon = const _ChipIcon(LucideIcons.sparkles),
      onOpen = null;

  const MentionChip.agent(this.label, {super.key, required this.icon})
    : tip = '',
      onOpen = null;

  final Widget icon;
  final String label;
  final String tip;
  final VoidCallback? onOpen;

  @override
  Widget build(BuildContext context) {
    final open = onOpen;
    final name = Row(
      mainAxisSize: MainAxisSize.min,
      spacing: WsMetrics.space1,
      children: [
        icon,
        Flexible(
          child: Text(
            label,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(
              color: context.ws.accent,
              fontWeight: WsMetrics.fwMedium,
            ),
          ),
        ),
      ],
    );
    final chip = open == null
        ? name
        : LineSolid(
            child: Semantics(
              button: true,
              child: MouseRegion(
                cursor: SystemMouseCursors.click,
                child: GestureDetector(onTap: open, child: name),
              ),
            ),
          );
    return tip.isEmpty ? chip : Tooltip(message: tip, child: chip);
  }
}

class _ChipIcon extends StatelessWidget {
  const _ChipIcon(this.icon);

  final IconData icon;

  @override
  Widget build(BuildContext context) =>
      Icon(icon, size: WsMetrics.iconSm, color: context.ws.accent);
}
