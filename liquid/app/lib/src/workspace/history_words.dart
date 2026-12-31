import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../format.dart';
import '../rust/api/history.dart';
import '../rust/api/section.dart' show BridgeMark;
import '../session/agents_state.dart' show HostAgent;
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'host_names.dart';
import 'roles.dart' show otherAgents;
import 'section/section_paragraph.dart' show markedStyle;
import 'value_change.dart';
import 'workspace_state.dart';

String dayOf(DateTime at, DateTime now) =>
    switch (calendarDay(now) - calendarDay(at)) {
      0 => 'Today',
      1 => 'Yesterday',
      _ when at.year == now.year => DateFormat.MMMd('en_US').format(at),
      _ => DateFormat.yMMMd('en_US').format(at),
    };

String whenOf(int at) {
  final time = DateTime.fromMillisecondsSinceEpoch(at);
  return '${dayOf(time, .now())} ${formatClock(time)}';
}

DateTime timeOf(BridgeEntry entry) =>
    .fromMillisecondsSinceEpoch(entry.at.toInt());

String actorName(
  WorkspaceState state,
  BridgeActor actor,
  List<HostAgent> agents,
) => switch (actor.kind) {
  .person => 'You',
  .automation =>
    state.automations.value
            .where((automation) => automation.id == actor.id)
            .firstOrNull
            ?.setup
            .name ??
        'An Automation',
  .agent => '${agentName(state, actor, agents)} for you',
};

String agentName(
  WorkspaceState state,
  BridgeActor actor,
  List<HostAgent> agents,
) {
  final host = actor.host;
  final name = switch (actor.id) {
    final id when id == state.builtInAgent => 'Tide',
    otherAgents => 'An agent',
    _ when host != null && _isLinked(state, host) => 'An agent',
    final id =>
      agents
              .where(
                (hosted) => hosted.address == null && hosted.agent.id == id,
              )
              .firstOrNull
              ?.name ??
          'An agent',
  };
  if (host == null || !_isLinked(state, host)) return name;
  return '$name on ${state.hostShown(host.id, host.name, ended: true)}';
}

bool _isLinked(WorkspaceState state, BridgeActorHost host) {
  final known = state.agentWork.knownHosts.value;
  return host.name.isNotEmpty ||
      host.id != known.thisComputer &&
          known.linked.any((linked) => linked.id == host.id);
}

String byLine(WorkspaceState state, BridgeEntry entry, List<HostAgent> agents) {
  final by = actorName(state, entry.actor, agents);
  final approver = entry.approver;
  if (approver == null) return by;
  return '$by, approved by ${lowerFirst(actorName(state, approver, agents))}';
}

String lowerFirst(String text) =>
    text.isEmpty ? text : '${text[0].toLowerCase()}${text.substring(1)}';

String? reviewOf(
  WorkspaceState state,
  BridgeEntry entry,
  List<HostAgent> agents,
) => entry.toReview
    ? 'To review'
    : switch (entry.keptBy) {
        final by? => 'Kept by ${lowerFirst(actorName(state, by, agents))}',
        null => null,
      };

String originName(BridgeOrigin origin) => switch (origin) {
  .app => 'App',
  .api => 'API',
  .automation => 'Automation',
  .cli => 'CLI',
};

TextSpan _told(BuildContext context, String text, List<BridgeTextSpan> values) {
  const value = BridgeMark(kind: .value);
  final style = markedStyle(
    const TextStyle(),
    const {.value: value},
    context.ws,
    context.look,
  );
  final spans = <TextSpan>[];
  var from = 0;
  for (final BridgeTextSpan(:start, :end) in values) {
    final shown = text.substring(start, end);
    spans.addAll([
      TextSpan(text: text.substring(from, start)),
      TextSpan(text: shown, style: style, semanticsLabel: '$shown, calculated'),
    ]);
    from = end;
  }
  return TextSpan(
    children: [
      ...spans,
      TextSpan(text: text.substring(from)),
    ],
  );
}

const _oneLine = 80;

String changeLabel(BridgeObjectChange change) =>
    change.place.field == null || change.name.isEmpty
    ? change.kind
    : '${change.kind} of “${change.name}”';

Widget changeRow(
  BuildContext context,
  BridgeObjectChange change, {
  bool back = false,
  bool restored = false,
}) {
  final ws = context.ws;
  final BridgeObjectChange(:before, :after, :valuesBefore, :valuesAfter) =
      change;
  Widget told(
    String told,
    String text,
    List<BridgeTextSpan> values, {
    required bool short,
  }) => Text.rich(
    TextSpan(
      children: [
        TextSpan(text: told),
        _told(context, text, values),
      ],
    ),
    maxLines: short ? 3 : null,
    overflow: short ? .ellipsis : null,
    style: smallStyle(ws.textFaint),
  );
  final (then, thenValues, now, nowValues) = restored
      ? (after, valuesAfter, before, valuesBefore)
      : (before, valuesBefore, after, valuesAfter);
  return Padding(
    padding: const .only(bottom: WsMetrics.space2),
    child: Column(
      crossAxisAlignment: .start,
      children: [
        Text(changeLabel(change), style: smallStyle(ws.textMuted)),
        if (back || restored)
          then != null
              ? told('Comes back: ', then, thenValues, short: true)
              : told('Goes away: ', now ?? '', nowValues, short: true)
        else if (before != null &&
            after != null &&
            valuesBefore.isEmpty &&
            valuesAfter.isEmpty &&
            !'$before$after'.contains('\n') &&
            before.length + after.length < _oneLine)
          ValueChange(before: before, after: after)
        else ...[
          Text.rich(_told(context, after ?? 'Deleted', valuesAfter)),
          before == null
              ? Text('New', style: smallStyle(ws.textFaint))
              : told('Was: ', before, valuesBefore, short: false),
        ],
      ],
    ),
  );
}
