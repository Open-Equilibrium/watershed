import 'dart:async';

import 'package:flutter/material.dart';

import '../agent/agents_section.dart' show AgentIcon;
import '../controls.dart';
import '../entry_switch.dart';
import '../rust/api/capability_sets.dart';
import '../rust/third_party/liquid_core.dart';
import '../session/agents_state.dart' show HostAgent;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'area_header.dart';
import 'area_meta.dart';
import 'area_page.dart';
import 'area_state.dart';
import 'catalog_changes.dart';
import 'catalog_dialogs.dart';
import 'entry_menus.dart';
import 'sync_report.dart' show serverName;

class const SetPage({
  super.key,
  required final CapabilitiesState caps,
  required final BridgeCapabilitySet set,
  required final List<HostAgent> agents,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => AreaPage(
    header: AreaHeader(
      caps: caps,
      crumbs: ['Capabilities', 'Capability sets', set.name],
      ask: 'The capability set “${set.name}”: ',
      menu: setMenu(context, caps, set, agents),
    ),
    title: set.name,
    children: [
      MetaLine(
        TextSpan(
          text: 'Capability set',
          children: editedBy(context, caps, set.edited, agents, context.ws),
        ),
      ),
      _bar(context),
      ..._instructions(context.ws),
      ..._skills(context.ws),
      ..._servers(context.ws),
      const SizedBox(height: WsMetrics.space3),
      Text(
        'Off: a server doesn’t start; a skill is hidden, its files and CLIs '
        'stay readable. Threads that use ${set.name} get a change from their '
        'next message.',
        style: captionStyle(context.ws.textFaint),
      ),
    ],
  );

  Widget _bar(BuildContext context) {
    final ws = context.ws;
    final standard = caps.tree.value?.defaultSet == set.id;
    final used = {
      for (final agent in agentsWith(set, agents)) agent.title: agent.agent,
    };
    return AreaBar(
      leading: switch (used.values.firstOrNull) {
        final agent? => AgentIcon(title: agent.title, icon: agent.icon),
        null => Icon(
          LucideIcons.layers,
          size: WsMetrics.iconMd,
          color: ws.textFaint,
        ),
      },
      line: [
        if (used.isEmpty && !standard)
          ('No agent’s threads start with this set', false)
        else ...[
          ('Default for ', false),
          ...strongNames(used.keys.toList()),
          if (standard) ...[
            if (used.isNotEmpty) (' and ', false),
            ('new threads without an agent', true),
          ],
        ],
      ],
      action: standard
          ? null
          : GhostButton(
              label: 'Make default for new threads',
              onPressed: () => unawaited(caps.setDefaultSet(set)),
            ),
    );
  }

  Widget _switch(String id, String name, IconData icon, bool indented) =>
      EntrySwitch(
        key: ValueKey('${set.id} $id'),
        icon: icon,
        name: name,
        label: '$name in ${set.name}',
        on: set.holds(id),
        indented: indented,
        onChanged: (on) => unawaited(caps.switchInSet(set, id, on)),
      );

  List<Widget> _grouped<T>(
    FolderKind kind,
    List<T> entries,
    String? Function(T entry) folderOf,
    Widget Function(T entry, bool indented) row,
  ) => [
    for (final (folder, held) in caps.tree.value!.grouped(
      kind,
      entries,
      folderOf,
    )) ...[
      if (folder != null && held.isNotEmpty)
        EntryLine(icon: LucideIcons.folder, name: folder.name),
      for (final entry in held) row(entry, folder != null),
    ],
  ];

  List<Widget> _instructions(WsPalette ws) {
    final instructions = caps.tree.value!.instructions;
    return [
      if (instructions.isNotEmpty) const _Heading('Instructions'),
      for (final entry in instructions)
        EntryLine(
          icon: LucideIcons.fileText,
          name: entry.name,
          trailing: Text('Every agent', style: captionStyle(ws.textFaint)),
        ),
    ];
  }

  List<Widget> _skills(WsPalette ws) {
    final tree = caps.tree.value!;
    return [
      const _Heading('Skills'),
      if (tree.liquidSkills.isNotEmpty) ...[
        const EntryLine(icon: LucideIcons.folder, name: liquidDefaults),
        EntryLine(
          icon: LucideIcons.bookText,
          name: [for (final skill in tree.liquidSkills) skill.name].join(', '),
          trailing: Text('Always on', style: captionStyle(ws.textFaint)),
          indented: true,
        ),
      ],
      ..._grouped(
        .skill,
        tree.skills,
        (skill) => skill.folder,
        (skill, indented) =>
            _switch(skill.id, skill.shown, LucideIcons.bookText, indented),
      ),
    ];
  }

  List<Widget> _servers(WsPalette ws) {
    final servers = caps.tree.value!.mcpServers;
    return [
      if (servers.isNotEmpty) const _Heading('MCP servers'),
      ..._grouped(.mcpServer, servers, (server) => server.folder, (
        server,
        indented,
      ) {
        final name = serverName(server.name);
        final row = _switch(server.id, name, LucideIcons.plug, indented);
        if (!set.switchedOff.contains(server.id)) return row;
        return Column(
          crossAxisAlignment: .stretch,
          children: [
            row,
            Row(
              children: [
                Expanded(
                  child: Text(
                    '$name was switched off because individual tool limits are no longer available. Turning it on gives access to all its tools.',
                    style: captionStyle(ws.textMuted),
                  ),
                ),
                GhostButton(
                  label: 'Dismiss',
                  onPressed: () =>
                      unawaited(caps.switchInSet(set, server.id, false)),
                ),
              ],
            ),
          ],
        );
      }),
    ];
  }
}

class const _Heading(final String text) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: const .only(top: WsMetrics.space3, bottom: WsMetrics.space1),
    child: Semantics(
      header: true,
      child: Text(
        text,
        style: captionStyle(context.ws.textMuted, weight: WsMetrics.fwSemibold),
      ),
    ),
  );
}
