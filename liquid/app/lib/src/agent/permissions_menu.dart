import 'package:flutter/material.dart';

import '../menu.dart';
import '../rust/api/session.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

(String, String) permissionsText(BridgePermissions mode) => switch (mode) {
  BridgePermissions.supervised => (
    'Supervised',
    'Ask before commands and file changes.',
  ),
  BridgePermissions.autoAcceptEdits => (
    'Auto-accept edits',
    'Auto-approve edits, ask before other actions.',
  ),
  BridgePermissions.auto => (
    'Auto',
    'Supported providers approve routine actions; others still ask.',
  ),
  BridgePermissions.fullAccess => (
    'Full access',
    'Allow commands and edits without prompts.',
  ),
};

IconData _permissionsIcon(BridgePermissions mode) => switch (mode) {
  BridgePermissions.supervised => LucideIcons.lock,
  BridgePermissions.autoAcceptEdits => LucideIcons.pencilLine,
  BridgePermissions.auto => LucideIcons.shieldCheck,
  BridgePermissions.fullAccess => LucideIcons.shieldOff,
};

class PermissionsMenu extends StatelessWidget {
  const PermissionsMenu({
    super.key,
    required this.value,
    required this.onChanged,
    this.note,
    this.group,
    this.menu,
    this.iconOnly = false,
  });

  final BridgePermissions value;
  final ValueChanged<BridgePermissions> onChanged;
  final String? note;
  final Object? group;
  final GlobalKey<MenuButtonState<BridgePermissions>>? menu;
  final bool iconOnly;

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
          borderRadius: BorderRadius.circular(WsMetrics.radiusRound),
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

class StartChip extends StatelessWidget {
  const StartChip({
    super.key,
    required this.icon,
    required this.label,
    this.menu = false,
    this.bare = false,
    this.iconOnly = false,
    this.trailing,
    this.leading,
    this.suffix,
  });

  final IconData icon;
  final Widget? leading;
  final Widget? suffix;
  final String label;
  final bool menu;
  final bool bare;
  final bool iconOnly;
  final IconData? trailing;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final gap = bare ? WsMetrics.space2 : WsMetrics.space1;
    final end = trailing ?? (menu ? LucideIcons.chevronDown : null);
    return Container(
      height: WsMetrics.sizeButton,
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
      decoration: bare ? null : roundedBox(null, border: ws.borderStrong),
      child: Row(
        mainAxisSize: MainAxisSize.min,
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
                overflow: TextOverflow.ellipsis,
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
