import 'package:flutter/material.dart';

import '../rust/api/capabilities_area.dart';
import '../rust/api/history.dart';
import '../session/agents_state.dart' show HostAgent;
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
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

String languageOf(String path) {
  final dot = path.lastIndexOf('.');
  final extension = dot < 0 ? '' : path.substring(dot + 1).toLowerCase();
  return switch (extension) {
    'py' => 'Python',
    'sh' || 'bash' || 'zsh' => 'Shell',
    'js' || 'mjs' || 'cjs' => 'JavaScript',
    'ts' => 'TypeScript',
    'json' => 'JSON',
    'rb' => 'Ruby',
    'toml' => 'TOML',
    'yaml' || 'yml' => 'YAML',
    'md' => 'Markdown',
    '' || 'txt' => 'Text',
    _ => extension.toUpperCase(),
  };
}

List<String> metaParts(CapabilitiesState caps, CapabilityItem item) {
  if (item.liquid case final liquid?) {
    return item.kind == BridgeCapabilityKind.skill
        ? ['Liquid’s skill', 'SKILL.md', 'read-only']
        : [
            '${item.name} in ${liquid.name}',
            languageOf(item.name),
            'read-only',
          ];
  }
  final tree = caps.tree.value;
  return switch (item.kind) {
    BridgeCapabilityKind.instruction => [
      'Instruction',
      '${ordinal((tree?.instructions.indexWhere((entry) => entry.id == item.id) ?? 0) + 1)} '
          'of ${tree?.instructions.length ?? 0} in CLAUDE.md and AGENTS.md',
    ],
    BridgeCapabilityKind.skill => ['Skill', 'SKILL.md'],
    BridgeCapabilityKind.mcpServer => ['MCP server', 'Claude Code and Codex'],
    _ => ['${item.name} in ${item.skill?.name}', languageOf(item.name)],
  };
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
    final line = Text.rich(
      key: const Key('capability meta'),
      TextSpan(
        children: [
          TextSpan(text: parts.join(dot)),
          if (item.liquid == null)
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
      style: TextStyle(
        fontSize: WsMetrics.fsCompact,
        height: WsMetrics.lhCompact / WsMetrics.fsCompact,
        color: ws.textFaint,
      ),
    );
    return Wrap(
      crossAxisAlignment: WrapCrossAlignment.center,
      spacing: WsMetrics.space2,
      children: [line, ?host],
    );
  }
}
