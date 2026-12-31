import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/section/section_links.dart' show pageLink;
import 'area_state.dart';
import 'entry_menus.dart';

List<String> crumbsOf(CapabilityItem item) => [
  'Capabilities',
  if (item.liquid case final liquid? when item.kind != .skill)
    liquid.name
  else if (item.skill case final skill? when item.kind != .skill)
    skill.name
  else
    switch (item.kind) {
      .instruction => 'Instructions',
      .mcpServer => 'MCP servers',
      _ => 'Skills',
    },
  item.title,
];

const _everyCrumb = 280.0;

class const AreaHeader({
  super.key,
  required final CapabilitiesState caps,
  required final List<String> crumbs,
  final String? ask,
  final EntryMenu? menu,
  final Widget? slot,
  final Widget? line,
}) extends StatelessWidget {
  factory AreaHeader.item(
    BuildContext context,
    CapabilitiesState caps,
    CapabilityItem item, [
    Widget? comments,
  ]) => AreaHeader(
    caps: caps,
    crumbs: crumbsOf(item),
    ask: !item.ours
        ? null
        : item.page
        ? '[${item.name}]($pageLink${item.id}) '
        : '`${item.name}` ',
    menu: itemMenu(context, caps, item),
    slot: item.page
        ? comments
        : item.ours
        ? caps.seams.checkSlot(item.id)
        : null,
  );

  @override
  Widget build(BuildContext context) {
    return Column(
      mainAxisSize: .min,
      crossAxisAlignment: .stretch,
      children: [_head(context), ?line ?? caps.seams.hostLine()],
    );
  }

  Widget _head(BuildContext context) {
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
              child: LayoutBuilder(
                builder: (context, room) => _crumbs(
                  ws,
                  room.maxWidth < _everyCrumb ? [crumbs.last] : crumbs,
                ),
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

  Widget _crumbs(WsPalette ws, List<String> shown) => Row(
    spacing: WsMetrics.space2,
    children: [
      for (final (index, crumb) in shown.indexed) ...[
        if (index > 0) Text('›', style: TextStyle(color: ws.textMuted)),
        if (index == shown.length - 1)
          Flexible(
            child: OneLine(
              crumb,
              TextStyle(color: ws.text, fontWeight: WsMetrics.fwMedium),
            ),
          )
        else
          Text(crumb, style: TextStyle(color: ws.textMuted)),
      ],
    ],
  );
}
