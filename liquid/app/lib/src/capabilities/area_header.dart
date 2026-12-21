import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/capabilities_area.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/section/section_links.dart' show pageLink;
import 'area_state.dart';
import 'entry_menus.dart';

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
  item.title,
];

class AreaHeader extends StatelessWidget {
  const AreaHeader({
    super.key,
    required this.caps,
    required this.crumbs,
    this.ask,
    this.menu,
    this.slot,
  });

  factory AreaHeader.item(
    BuildContext context,
    CapabilitiesState caps,
    CapabilityItem item,
  ) => AreaHeader(
    caps: caps,
    crumbs: crumbsOf(item),
    ask: !item.ours
        ? null
        : item.page
        ? '[${item.name}]($pageLink${item.id}) '
        : '`${item.name}` ',
    menu: itemMenu(context, caps, item),
    slot: item.page || !item.ours ? null : caps.seams.checkSlot(item.id),
  );

  final CapabilitiesState caps;
  final List<String> crumbs;
  final String? ask;
  final EntryMenu? menu;
  final Widget? slot;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final askLiquid = caps.workspace.askLiquid;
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
            Expanded(
              child: Row(
                spacing: WsMetrics.space2,
                children: [
                  for (final (index, crumb) in crumbs.indexed) ...[
                    if (index > 0)
                      Text('›', style: TextStyle(color: ws.textMuted)),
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
                ],
              ),
            ),
            ?slot,
            if (ask case final ask? when askLiquid != null)
              GhostButton(
                icon: LucideIcons.sparkles,
                label: 'Ask Tide',
                onPressed: () => askLiquid(ask),
              ),
            if (menu case final menu?)
              MenuButton<VoidCallback>(
                tooltip: 'More actions',
                semanticsLabel: '${crumbs.last} options',
                icon: LucideIcons.ellipsis,
                onSelected: (run) => run(),
                entries: menu,
              ),
          ],
        ),
      ),
    );
  }
}
