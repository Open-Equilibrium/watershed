import 'package:flutter/material.dart';

import '../controls.dart';
import '../session/task_tree.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agents_section.dart';

final _mentionQuery = RegExp(r'^@(\S*)$');

typedef MentionChoice = ({String name, String detail, bool agent});

List<MentionChoice> mentionChoices(
  TextEditingValue value,
  List<RunningInstance> running, {
  List<MentionChoice> agents = const [],
}) {
  final query = _mentionQuery.firstMatch(value.text)?.group(1);
  if (query == null || value.selection.baseOffset != value.text.length) {
    return const [];
  }
  final wanted = query.toLowerCase();
  return [
    for (final agent in agents)
      if (agent.name.toLowerCase().contains(wanted)) agent,
    for (final instance in running)
      if (instance.name.toLowerCase().contains(wanted))
        (name: instance.name, detail: instance.phase, agent: false),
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
      if (index == 0 || choices[index - 1].agent != choice.agent)
        const MenuHeading(''),
      MenuRow(label: choice.name),
    ],
  ]);

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final entries = <MenuEntry>[];
    final entryOf = <int, int>{};
    for (final (index, choice) in choices.indexed) {
      if (index == 0 || choices[index - 1].agent != choice.agent) {
        entries.add(MenuHeading(choice.agent ? 'Agents' : 'Running instances'));
      }
      entryOf[index] = entries.length;
      entries.add(
        MenuRow.custom(
          leading: choice.agent
              ? AgentInitial(choice.name[0].toUpperCase())
              : Icon(
                  LucideIcons.loader,
                  size: WsMetrics.iconMd,
                  color: ws.accent,
                ),
          child: Text(
            choice.name,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: choice.agent ? null : monoStyle(context),
          ),
          trailing: Text(
            choice.detail,
            style: TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textFaint),
          ),
          onTap: () => onChoose(choice),
        ),
      );
    }
    final choiceAt = {
      for (final MapEntry(:key, :value) in entryOf.entries) value: key,
    };
    return Menu(
      width: 340,
      highlight: entryOf[chosen] ?? 0,
      onHighlight: (entry) {
        if (choiceAt[entry] case final index?) onHover(index);
      },
      entries: entries,
    );
  }
}
