import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/capabilities_area.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/section/section_links.dart' show pageLink;
import 'area_state.dart';
import 'dialogs.dart';

typedef ItemAction = ({
  IconData icon,
  String label,
  bool danger,
  VoidCallback run,
});

List<ItemAction?> itemActions(
  BuildContext context,
  CapabilitiesState caps,
  CapabilityItem item,
) {
  if (item.liquid != null || item.hostOnly) return const [];
  final noun = switch (item.kind) {
    BridgeCapabilityKind.instruction => 'instruction',
    BridgeCapabilityKind.skill => 'skill',
    BridgeCapabilityKind.mcpServer => 'MCP server',
    _ => 'file',
  };
  void history() => caps.workspace.history.value = item.page
      ? (block: null, name: item.name, page: item.id)
      : (block: item.id, name: item.name, page: null);
  return [
    if (item.skill case final skill?
        when item.kind == BridgeCapabilityKind.skill)
      (
        icon: LucideIcons.plus,
        label: 'Add file…',
        danger: false,
        run: () => unawaited(addFileAsked(context, caps, skill)),
      ),
    if (item.kind != BridgeCapabilityKind.instruction)
      (
        icon: LucideIcons.pencil,
        label: 'Rename…',
        danger: false,
        run: () => unawaited(renameAsked(context, caps, item)),
      ),
    (icon: LucideIcons.clock, label: 'History', danger: false, run: history),
    null,
    (
      icon: LucideIcons.trash,
      label: 'Delete $noun…',
      danger: true,
      run: () => unawaited(deleteAsked(context, caps, item)),
    ),
  ];
}

List<String> crumbsOf(CapabilityItem item) => [
  'Capabilities',
  if (item.liquid case final liquid?
      when item.kind != BridgeCapabilityKind.skill)
    liquid.name
  else if (item.skill case final skill?
      when item.kind != BridgeCapabilityKind.skill)
    skill.name
  else
    switch (item.kind) {
      BridgeCapabilityKind.instruction => 'Instructions',
      BridgeCapabilityKind.mcpServer => 'MCP servers',
      _ => 'Skills',
    },
  item.fileName,
];

class AreaHeader extends StatelessWidget {
  const AreaHeader({super.key, required this.caps, required this.item});

  final CapabilitiesState caps;
  final CapabilityItem item;

  void _ask() {
    final link = item.page
        ? '[${item.name}]($pageLink${item.id}) '
        : '`${item.name}` ';
    caps.workspace.askLiquid?.call(link);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final crumbs = crumbsOf(item);
    final actions = itemActions(context, caps, item);
    final slot = item.page || item.liquid != null || item.hostOnly
        ? null
        : caps.seams.checkSlot(item.id);
    return Container(
      key: const Key('capability header'),
      height: WsMetrics.rowHeader,
      padding: const EdgeInsetsDirectional.only(
        start: WsMetrics.space6,
        end: 10,
      ),
      child: DefaultTextStyle.merge(
        style: const TextStyle(
          fontSize: WsMetrics.fsCompact,
          height: WsMetrics.lhCompact / WsMetrics.fsCompact,
        ),
        child: Row(
          spacing: WsMetrics.space2,
          children: [
            for (final (index, crumb) in crumbs.indexed) ...[
              if (index > 0) Text('›', style: TextStyle(color: ws.textMuted)),
              if (index == crumbs.length - 1)
                Flexible(
                  child: Text(
                    crumb,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      color: ws.text,
                      fontWeight: WsMetrics.fwMedium,
                    ),
                  ),
                )
              else
                Text(crumb, style: TextStyle(color: ws.textMuted)),
            ],
            const Spacer(),
            ?slot,
            if (item.liquid == null &&
                !item.hostOnly &&
                caps.workspace.askLiquid != null)
              GhostButton(
                icon: LucideIcons.sparkles,
                label: 'Ask Tide',
                onPressed: _ask,
              ),
            if (actions.isNotEmpty)
              MenuButton<VoidCallback>(
                tooltip: 'More actions',
                semanticsLabel: '${item.fileName} options',
                icon: LucideIcons.ellipsis,
                onSelected: (run) => run(),
                entries: (choose) => [
                  for (final action in actions)
                    if (action == null)
                      const MenuDivider()
                    else
                      MenuRow(
                        icon: action.icon,
                        label: action.label,
                        danger: action.danger,
                        onTap: () => choose(action.run),
                      ),
                ],
              ),
          ],
        ),
      ),
    );
  }
}
