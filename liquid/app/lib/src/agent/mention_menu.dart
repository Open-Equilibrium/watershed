import 'package:flutter/material.dart';

import '../menu.dart';
import '../session/task_tree.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agents_section.dart';

final _mentionQuery = RegExp(r'^@(\S*)$');

enum MentionKind { agent, instance, file }

typedef MentionChoice = ({String name, String detail, MentionKind kind});

/// The text after a composer's leading `@`, or null when the composer is not at one.
String? mentionQuery(TextEditingValue value) {
  final query = _mentionQuery.firstMatch(value.text)?.group(1);
  if (query == null || value.selection.baseOffset != value.text.length) {
    return null;
  }
  return query;
}

List<MentionChoice> mentionChoices(
  TextEditingValue value,
  List<RunningInstance> running, {
  List<MentionChoice> agents = const [],
}) {
  final query = mentionQuery(value);
  if (query == null) return const [];
  final wanted = query.toLowerCase();
  return [
    for (final agent in agents)
      if (agent.name.toLowerCase().contains(wanted)) agent,
    for (final instance in running)
      if (instance.name.toLowerCase().contains(wanted))
        (
          name: instance.name,
          detail: instance.phase,
          kind: MentionKind.instance,
        ),
  ];
}

class MentionMenu extends StatelessWidget {
  const MentionMenu({
    super.key,
    required this.choices,
    required this.chosen,
    required this.onChoose,
    required this.onHover,
  });

  final List<MentionChoice> choices;
  final int chosen;
  final ValueChanged<MentionChoice> onChoose;
  final ValueChanged<int> onHover;

  static double heightFor(List<MentionChoice> choices) => Menu.heightOf([
    for (final (index, choice) in choices.indexed) ...[
      if (index == 0 || choices[index - 1].kind != choice.kind)
        const MenuHeading(''),
      MenuRow(label: choice.name),
    ],
  ]);

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Picker(
      count: choices.length,
      chosen: chosen,
      onChoose: onHover,
      onTake: (index) => onChoose(choices[index]),
      before: {
        for (final (index, choice) in choices.indexed)
          if (index == 0 || choices[index - 1].kind != choice.kind)
            index: MenuHeading(switch (choice.kind) {
              MentionKind.agent => 'Agents',
              MentionKind.instance => 'Running instances',
              MentionKind.file => 'Files',
            }),
      },
      width: 340,
    ).menu((index, take) {
      final choice = choices[index];
      return MenuRow.custom(
        leading: switch (choice.kind) {
          MentionKind.agent => AgentInitial(choice.name[0].toUpperCase()),
          MentionKind.instance => Icon(
            LucideIcons.loader,
            size: WsMetrics.iconMd,
            color: ws.accent,
          ),
          MentionKind.file => Icon(
            LucideIcons.file,
            size: WsMetrics.iconMd,
            color: ws.textMuted,
          ),
        },
        child: Text(
          choice.name,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: choice.kind == MentionKind.agent ? null : monoStyle(context),
        ),
        trailing: Text(
          choice.detail,
          style: TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textFaint),
        ),
        onTap: take,
      );
    }, framed: true);
  }
}
