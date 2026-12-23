import 'package:flutter/material.dart';

import '../menu.dart';
import '../rust/api/session.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

(String, String) permissionsText(BridgePermissions mode) => switch (mode) {
  .supervised => ('Supervised', 'Ask before commands and file changes.'),
  .autoAcceptEdits => (
    'Auto-accept edits',
    'Auto-approve edits, ask before other actions.',
  ),
  .auto => (
    'Auto',
    'Supported providers approve routine actions; others still ask.',
  ),
  .fullAccess => ('Full access', 'Allow commands and edits without prompts.'),
};

IconData _permissionsIcon(BridgePermissions mode) => switch (mode) {
  .supervised => LucideIcons.lock,
  .autoAcceptEdits => LucideIcons.pencilLine,
  .auto => LucideIcons.shieldCheck,
  .fullAccess => LucideIcons.shieldOff,
};

class const PermissionsMenu({
  super.key,
  required final BridgePermissions value,
  required final ValueChanged<BridgePermissions> onChanged,
  final String? note,
  final Object? group,
  final GlobalKey<MenuButtonState<BridgePermissions>>? menu,
  final bool iconOnly = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final (name, description) = permissionsText(value);
    return MenuButton<BridgePermissions>(
      key: menu,
      group: group,
      above: true,
      end: true,
      fromChecked: true,
      onSelected: onChanged,
      width: 280,
      entries: (choose) => [
        if (note case final note?) MenuHeading(note),
        for (final mode in BridgePermissions.values)
          MenuRow(
            label: permissionsText(mode).$1,
            description: permissionsText(mode).$2,
            icon: _permissionsIcon(mode),
            wrap: true,
            checked: mode == value,
            onTap: () => choose(mode),
          ),
      ],
      trigger: (open) => Tooltip(
        message: 'Permissions: $name. $description',
        child: InkWell(
          key: const Key('permissions'),
          borderRadius: .circular(WsMetrics.radiusRound),
          focusColor: context.ws.glassHighlightRim,
          onTap: open,
          child: StartChip(
            icon: _permissionsIcon(value),
            label: name,
            iconOnly: iconOnly,
            bare: true,
            menu: true,
          ),
        ),
      ),
    );
  }
}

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
            Flexible(
              child: Text(
                label,
                maxLines: 1,
                overflow: .ellipsis,
                style: compactStyle(ws.textMuted),
              ),
            ),
          ?suffix,
          if (end != null)
            Icon(end, size: bare ? WsMetrics.iconSm : 13, color: ws.textFaint),
        ],
      ),
    );
  }
}
