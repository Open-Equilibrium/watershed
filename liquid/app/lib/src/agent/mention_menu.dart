import 'package:flutter/material.dart';

import '../menu.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agents_section.dart';

enum MentionKind {
  agent('Agents', '@'),
  file('Files', '@'),
  skill('Skills', r'$'),
  builtIn('Commands', '/'),
  command('Commands', '/');

  const MentionKind(this.heading, this.sign);

  final String heading;
  final String sign;
}

typedef MentionChoice = ({
  String name,
  String? label,
  String detail,
  MentionKind kind,
  String icon,
});

String _labelOf(MentionChoice choice) => switch (choice.kind) {
  MentionKind.command || MentionKind.builtIn => '/${choice.name}',
  _ => choice.label ?? choice.name,
};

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

  static const _labelWidth = 220.0;

  static double heightFor(List<MentionChoice> choices) => Menu.heightOf([
    for (final (index, choice) in choices.indexed) ...[
      if (_startsGroup(choices, index)) const MenuHeading(''),
      MenuRow(label: _labelOf(choice)),
    ],
  ]);

  static bool _startsGroup(List<MentionChoice> choices, int index) =>
      index == 0 ||
      choices[index - 1].kind.heading != choices[index].kind.heading;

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
          if (_startsGroup(choices, index))
            index: MenuHeading(choice.kind.heading),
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
          MentionKind.command || MentionKind.builtIn => Icon(
            LucideIcons.terminal,
            size: WsMetrics.iconMd,
            color: ws.textMuted,
          ),
        },
        child: Row(
          spacing: WsMetrics.space3,
          children: [
            ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: _labelWidth),
              child: Text(
                _labelOf(choice),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: choice.kind == MentionKind.agent
                    ? null
                    : monoStyle(context),
              ),
            ),
            Expanded(
              child: Text(
                choice.detail,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                textAlign: TextAlign.end,
                style: smallStyle(ws.textFaint),
              ),
            ),
          ],
        ),
        onTap: take,
      );
    }, framed: true);
  }
}
