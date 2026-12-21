import 'dart:async';

import 'package:flutter/material.dart';

import '../agent/agents_section.dart' show AgentIcon;
import '../controls.dart';
import '../entry_switch.dart';
import '../rust/api/capability_sets.dart';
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
import 'glyphs.dart';
import 'sync_report.dart';

class SetPage extends StatelessWidget {
  const SetPage({
    super.key,
    required this.caps,
    required this.set,
    required this.agents,
  });

  final CapabilitiesState caps;
  final BridgeCapabilitySet set;
  final List<HostAgent> agents;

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
          children: editedBy(caps, set.edited, agents, context.ws),
        ),
      ),
      _bar(context),
      ..._instructions(context),
      ..._skills(context),
      ..._servers(context),
      const SizedBox(height: WsMetrics.space3),
      _Faint(
        'Off: a server doesn’t start; a skill is hidden, its files and CLIs '
        'stay readable. Threads that use ${set.name} get a change from their '
        'next message.',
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
          CapabilityGlyphs.set,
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
    BridgeFolderKind kind,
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

  List<Widget> _instructions(BuildContext context) {
    final instructions = caps.tree.value!.instructions;
    return [
      if (instructions.isNotEmpty) const _Heading('Instructions'),
      for (final entry in instructions)
        EntryLine(
          icon: LucideIcons.fileText,
          name: entry.name,
          trailing: const _Faint('Every agent'),
        ),
    ];
  }

  List<Widget> _skills(BuildContext context) {
    final tree = caps.tree.value!;
    return [
      const _Heading('Skills'),
      if (tree.liquidSkills.isNotEmpty) ...[
        const EntryLine(icon: LucideIcons.folder, name: liquidDefaults),
        EntryLine(
          icon: CapabilityGlyphs.skill,
          name: [for (final skill in tree.liquidSkills) skill.name].join(', '),
          trailing: const _Faint('Always on'),
          indented: true,
        ),
      ],
      ..._grouped(
        BridgeFolderKind.skill,
        tree.skills,
        (skill) => skill.folder,
        (skill, indented) =>
            _switch(skill.id, skill.shown, CapabilityGlyphs.skill, indented),
      ),
    ];
  }

  List<Widget> _servers(BuildContext context) {
    final servers = caps.tree.value!.mcpServers;
    return [
      if (servers.isNotEmpty) const _Heading('MCP servers'),
      ..._grouped(
        BridgeFolderKind.mcpServer,
        servers,
        (server) => server.folder,
        (server, indented) => _switch(
          server.id,
          serverName(server.name),
          CapabilityGlyphs.server,
          indented,
        ),
      ),
    ];
  }
}

class _Heading extends StatelessWidget {
  const _Heading(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(
      top: WsMetrics.space3,
      bottom: WsMetrics.space1,
    ),
    child: Text(
      text,
      style: TextStyle(
        fontSize: WsMetrics.fsSmall,
        height: WsMetrics.lhSmall / WsMetrics.fsSmall,
        fontWeight: WsMetrics.fwSemibold,
        color: context.ws.textMuted,
      ),
    ),
  );
}

class _Faint extends StatelessWidget {
  const _Faint(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Text(
    text,
    style: TextStyle(
      fontSize: WsMetrics.fsSmall,
      height: WsMetrics.lhSmall / WsMetrics.fsSmall,
      color: context.ws.textFaint,
    ),
  );
}
