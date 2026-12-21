import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/capability_sets.dart';
import '../session/agents_state.dart' show HostAgent;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'area_header.dart';
import 'area_meta.dart';
import 'area_page.dart';
import 'area_state.dart';
import 'catalog_dialogs.dart';
import 'entry_menus.dart';
import 'sync_report.dart' show listed;
import 'tide_skill.dart';

class CliPage extends StatelessWidget {
  const CliPage({
    super.key,
    required this.caps,
    required this.cli,
    required this.agents,
  });

  final CapabilitiesState caps;
  final BridgeCliEntry cli;
  final List<HostAgent> agents;

  String get _taught => switch (caps.notes.value.naming(cli)) {
    _ when cli.id == liqId => 'CLI · Taught by Liquid’s skills',
    null => 'CLI',
    [] => 'CLI · no skill names it',
    final skills => 'CLI · named by ${listed(skills)}',
  };

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final own = cli.id == liqId;
    return AreaPage(
      header: AreaHeader(
        caps: caps,
        crumbs: ['Capabilities', 'CLIs and scripts', cli.name],
        ask: own ? null : '`${cli.name}` ',
        menu: cliMenu(context, caps, cli),
      ),
      title: cli.name,
      children: [
        MetaLine(
          TextSpan(
            text: _taught,
            children: editedBy(caps, cli.edited, agents, ws),
          ),
        ),
        const SizedBox(height: WsMetrics.space4),
        if (cli.description.isNotEmpty)
          Padding(
            padding: const EdgeInsets.only(bottom: WsMetrics.space3),
            child: Text(
              cli.description,
              style: TextStyle(
                fontSize: WsMetrics.fsProse,
                height: WsMetrics.lhProse / WsMetrics.fsProse,
                color: ws.text,
              ),
            ),
          ),
        Container(
          padding: const EdgeInsets.symmetric(
            horizontal: WsMetrics.space3,
            vertical: WsMetrics.space2,
          ),
          decoration: BoxDecoration(
            color: ws.recess,
            borderRadius: BorderRadius.circular(WsMetrics.radius),
          ),
          child: SelectableText(
            cli.command,
            style: codeStyle(context).copyWith(color: ws.text),
          ),
        ),
        const SizedBox(height: WsMetrics.space3),
        Text(
          'Sets don’t hold CLIs: an agent can run any CLI its account can '
          'reach.',
          style: TextStyle(
            fontSize: WsMetrics.fsSmall,
            height: WsMetrics.lhSmall / WsMetrics.fsSmall,
            color: ws.textFaint,
          ),
        ),
        if (!own)
          Padding(
            padding: const EdgeInsets.only(top: WsMetrics.space4),
            child: Transform.translate(
              offset: const Offset(-buttonPadding, 0),
              child: Wrap(
                spacing: WsMetrics.space2,
                runSpacing: WsMetrics.space2,
                children: [
                  SecondaryButton(
                    label: 'Edit…',
                    onPressed: () => unawaited(cliAsked(context, caps, cli)),
                  ),
                  if (canMakeSkill(caps, cli))
                    GhostButton(
                      icon: LucideIcons.sparkles,
                      label: 'Make a skill with Tide',
                      onPressed: () => unawaited(makeSkillWithTide(caps, cli)),
                    ),
                ],
              ),
            ),
          ),
      ],
    );
  }
}
