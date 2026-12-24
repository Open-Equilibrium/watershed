import 'package:flutter/material.dart';

import '../addressed_text.dart';
import '../format.dart' show plural;
import '../highlight.dart';
import '../rust/api/capabilities_area.dart';
import '../rust/api/history.dart';
import '../session/agents_state.dart' show HostAgent;
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/language_picker.dart' show languageLabel;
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
    return item.kind == .skill
        ? ['Liquid’s skill', 'SKILL.md', 'read-only']
        : [
            '${item.name} in ${liquid.name}',
            languageLabel(languageOf(item.name)),
            'read-only',
          ];
  }
  final tree = caps.tree.value;
  return switch (item.kind) {
    .instruction when item.hostOnly => ['Instruction'],
    .instruction => [
      'Instruction',
      '${ordinal((tree?.instructions.indexWhere((entry) => entry.id == item.id) ?? 0) + 1)} '
          'of ${tree?.instructions.length ?? 0} in CLAUDE.md and AGENTS.md',
    ],
    .skill => ['Skill', 'SKILL.md'],
    .mcpServer => ['MCP server'],
    _ => [
      '${item.name} in ${item.skill?.name}',
      languageLabel(languageOf(item.name)),
    ],
  };
}

String changesToReview(int count) => '${plural(count, 'change')} to review';

class const MetaLine(final TextSpan line, {super.key}) extends StatelessWidget {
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

(String, Color) _by(
  CapabilitiesState caps,
  BridgeActor actor,
  List<HostAgent> agents,
  WsPalette ws,
) => switch (actor.kind) {
  .person => (actor.person ?? 'you', ws.person),
  .agent => (
    agentName(caps.workspace, actor, agents),
    actor.id == caps.workspace.builtInAgent ? ws.tide : ws.text,
  ),
  .automation => (actorName(caps.workspace, actor, agents), ws.text),
};

List<TextSpan> editedBy(
  BuildContext context,
  CapabilitiesState caps,
  BridgeCapabilityEdit? edited,
  List<HostAgent> agents,
  WsPalette ws,
) {
  if (edited == null) return const [];
  final (name, color) = _by(caps, edited.actor, agents, ws);
  return [
    TextSpan(text: ' · edited ${editedWhen(edited.at)} by '),
    TextSpan(
      children: addressedSpans(context, name),
      style: TextStyle(color: color, fontWeight: WsMetrics.fwSemibold),
    ),
  ];
}

class const AreaMeta({
  super.key,
  required final CapabilitiesState caps,
  required final CapabilityItem item,
  final List<HostAgent> agents = const [],
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final parts = metaParts(caps, item);
    final changes = caps.seams.changeCount(item.id);
    final host = item.liquid == null ? caps.seams.hostPart(item.id) : null;
    const dot = ' · ';
    final line = MetaLine(
      TextSpan(
        children: [
          TextSpan(text: parts.join(dot)),
          if (changes > 0)
            TextSpan(text: '$dot${changesToReview(changes)}')
          else if (item.liquid == null && !item.hostOnly)
            if (item.edited == null)
              const TextSpan(text: '${dot}new')
            else
              ...editedBy(context, caps, item.edited, agents, ws),
        ],
      ),
    );
    return Wrap(
      crossAxisAlignment: .center,
      spacing: WsMetrics.space2,
      children: [line, ?host],
    );
  }
}
