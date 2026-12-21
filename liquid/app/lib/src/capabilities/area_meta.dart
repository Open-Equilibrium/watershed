import 'package:flutter/material.dart';

import '../highlight.dart';
import '../rust/api/capabilities_area.dart';
import '../rust/api/history.dart';
import '../session/agents_state.dart' show HostAgent;
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/code_block.dart' show languageLabel;
import '../workspace/history_dialog.dart' show actorName, agentName;
import '../workspace/page_edited.dart' show editedWhen;
import 'area_state.dart';

String ordinal(int n) {
  final teen = n % 100 >= 11 && n % 100 <= 13;
  final suffix = teen
      ? 'th'
      : switch (n % 10) {
          1 => 'st',
          2 => 'nd',
          3 => 'rd',
          _ => 'th',
        };
  return '$n$suffix';
}

List<String> metaParts(CapabilitiesState caps, CapabilityItem item) {
  if (item.liquid case final liquid?) {
    return item.kind == BridgeCapabilityKind.skill
        ? ['Liquid’s skill', 'SKILL.md', 'read-only']
        : [
            '${item.name} in ${liquid.name}',
            languageLabel(languageOf(item.name)),
            'read-only',
          ];
  }
  final tree = caps.tree.value;
  return switch (item.kind) {
    BridgeCapabilityKind.instruction when item.hostOnly => ['Instruction'],
    BridgeCapabilityKind.instruction => [
      'Instruction',
      '${ordinal((tree?.instructions.indexWhere((entry) => entry.id == item.id) ?? 0) + 1)} '
          'of ${tree?.instructions.length ?? 0} in CLAUDE.md and AGENTS.md',
    ],
    BridgeCapabilityKind.skill => ['Skill', 'SKILL.md'],
    BridgeCapabilityKind.mcpServer => ['MCP server'],
    _ => [
      '${item.name} in ${item.skill?.name}',
      languageLabel(languageOf(item.name)),
    ],
  };
}

class MetaLine extends StatelessWidget {
  const MetaLine(this.line, {super.key});

  final TextSpan line;

  @override
  Widget build(BuildContext context) => Text.rich(
    key: const Key('capability meta'),
    line,
    style: TextStyle(
      fontSize: WsMetrics.fsCompact,
      height: WsMetrics.lhCompact / WsMetrics.fsCompact,
      color: context.ws.textFaint,
    ),
  );
}

class AreaMeta extends StatelessWidget {
  const AreaMeta({
    super.key,
    required this.caps,
    required this.item,
    this.agents = const [],
  });

  final CapabilitiesState caps;
  final CapabilityItem item;
  final List<HostAgent> agents;

  (String, Color) _by(WsPalette ws, BridgeActor actor) => switch (actor.kind) {
    BridgeActorKind.person => (actor.person ?? 'you', ws.person),
    BridgeActorKind.agent => (
      agentName(caps.workspace, actor, agents),
      actor.id == caps.workspace.builtInAgent ? ws.tide : ws.text,
    ),
    BridgeActorKind.automation => (
      actorName(caps.workspace, actor, agents),
      ws.text,
    ),
  };

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final edited = item.edited;
    final parts = metaParts(caps, item);
    final by = edited == null ? null : _by(ws, edited.actor);
    final host = item.liquid == null ? caps.seams.hostPart(item.id) : null;
    const dot = ' · ';
    final line = MetaLine(
      TextSpan(
        children: [
          TextSpan(text: parts.join(dot)),
          if (item.liquid == null && !item.hostOnly)
            if (by case (final name, final color)) ...[
              TextSpan(text: '${dot}edited ${editedWhen(edited!.at)} by '),
              TextSpan(
                text: name,
                style: TextStyle(
                  color: color,
                  fontWeight: WsMetrics.fwSemibold,
                ),
              ),
            ] else
              const TextSpan(text: '${dot}new'),
        ],
      ),
    );
    return Wrap(
      crossAxisAlignment: WrapCrossAlignment.center,
      spacing: WsMetrics.space2,
      children: [line, ?host],
    );
  }
}
