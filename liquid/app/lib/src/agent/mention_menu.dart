import 'package:flutter/material.dart';

import '../menu.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agents_section.dart';

final _mentionQuery = RegExp(r'^([@$/])(\S*)$');

enum MentionKind { agent, file, skill, command }

typedef MentionChoice = ({
  String name,
  String? label,
  String detail,
  MentionKind kind,
  String icon,
});

({String trigger, String query})? mentionOf(TextEditingValue value) {
  final match = _mentionQuery.firstMatch(value.text);
  if (match == null || value.selection.baseOffset != value.text.length) {
    return null;
  }
  return (trigger: match[1]!, query: match[2]!);
}

String? mentionQuery(TextEditingValue value) {
  final mention = mentionOf(value);
  return mention?.trigger == '@' ? mention!.query : null;
}

List<MentionChoice> mentionChoices(
  TextEditingValue value, {
  List<MentionChoice> agents = const [],
}) {
  final query = mentionQuery(value);
  if (query == null) return const [];
  final wanted = query.toLowerCase();
  return [
    for (final agent in agents)
      if (agent.name.toLowerCase().contains(wanted) ||
          (agent.label ?? '').toLowerCase().contains(wanted))
        agent,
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
      MenuRow(label: choice.label ?? choice.name),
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
              MentionKind.file => 'Files',
              MentionKind.skill => 'Skills',
              MentionKind.command => 'Commands',
            }),
      },
      width: 340,
    ).menu((index, take) {
      final choice = choices[index];
      return MenuRow.custom(
        leading: switch (choice.kind) {
          MentionKind.agent => AgentIcon(
            title: choice.label ?? choice.name,
            icon: choice.icon,
          ),
          MentionKind.file => Icon(
            LucideIcons.file,
            size: WsMetrics.iconMd,
            color: ws.textMuted,
          ),
          MentionKind.skill => Icon(
            LucideIcons.sparkles,
            size: WsMetrics.iconMd,
            color: ws.textMuted,
          ),
          MentionKind.command => Icon(
            LucideIcons.terminal,
            size: WsMetrics.iconMd,
            color: ws.textMuted,
          ),
        },
        child: Text(
          choice.label ?? choice.name,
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
