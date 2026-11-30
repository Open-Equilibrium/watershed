import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'page_editor.dart' show codeShortcut, markdownShortcuts;

@immutable
class SlashCommand {
  const SlashCommand(
    this.label,
    this.icon, {
    this.style,
    this.block,
    this.description,
    this.layout = BridgeLayout.table,
  });

  final BridgeLayout layout;

  final String label;
  final IconData icon;
  final BridgeTextStyle? style;

  final BridgeBlockKind? block;

  final String? description;

  String? get shortcut => block == BridgeBlockKind.code
      ? codeShortcut
      : markdownShortcuts.entries
            .where((shortcut) => style != null && shortcut.value == style)
            .firstOrNull
            ?.key
            .trimRight();
}

const slashCommands = [
  SlashCommand('Text', LucideIcons.text, style: BridgeTextStyle.paragraph),
  SlashCommand(
    'Heading 1',
    LucideIcons.heading1,
    style: BridgeTextStyle.heading1,
  ),
  SlashCommand(
    'Heading 2',
    LucideIcons.heading2,
    style: BridgeTextStyle.heading2,
  ),
  SlashCommand(
    'Heading 3',
    LucideIcons.heading3,
    style: BridgeTextStyle.heading3,
  ),
  SlashCommand(
    'Bulleted list',
    LucideIcons.list,
    style: BridgeTextStyle.bullet,
  ),
  SlashCommand(
    'Numbered list',
    LucideIcons.listOrdered,
    style: BridgeTextStyle.numbered,
  ),
  SlashCommand(
    'To-do list',
    LucideIcons.squareCheck,
    style: BridgeTextStyle.todo,
  ),
  SlashCommand('Quote', LucideIcons.textQuote, style: BridgeTextStyle.quote),
  SlashCommand(
    'Code',
    LucideIcons.code,
    block: BridgeBlockKind.code,
    description: 'Code with syntax colors',
  ),
  SlashCommand(
    'Media',
    LucideIcons.image,
    block: BridgeBlockKind.media,
    description: 'An image or a file',
  ),
  SlashCommand(
    'Table',
    LucideIcons.table,
    block: BridgeBlockKind.database,
    description: 'A new or existing Table',
  ),
  SlashCommand(
    'Board',
    LucideIcons.kanban,
    block: BridgeBlockKind.database,
    description: 'A Table as a Board',
    layout: BridgeLayout.board,
  ),
  SlashCommand(
    'Calendar',
    LucideIcons.calendar,
    block: BridgeBlockKind.database,
    description: 'A Table as a Calendar',
    layout: BridgeLayout.calendar,
  ),
  SlashCommand(
    'Math',
    LucideIcons.sigma,
    block: BridgeBlockKind.math,
    description: 'A formula in LaTeX',
  ),
  SlashCommand(
    'Chart',
    LucideIcons.barChart3,
    block: BridgeBlockKind.chart,
    description: 'Draws data from a Table or a calculation',
  ),
  SlashCommand(
    'Calculation',
    LucideIcons.calculator,
    block: BridgeBlockKind.calculation,
    description: 'Labeled values, from one line to a report',
  ),
  SlashCommand(
    'Whiteboard',
    LucideIcons.presentation,
    block: BridgeBlockKind.whiteboard,
    description: 'Draw, and place shapes and text',
  ),
];

List<SlashCommand> slashCommandsFor(String query) => [
  for (final choice in slashCommands)
    if (choice.label.toLowerCase().contains(query.toLowerCase())) choice,
];

class SlashCommands extends StatelessWidget {
  const SlashCommands({
    super.key,
    required this.choices,
    required this.chosen,
    required this.onChoose,
    required this.onHover,
  });

  final List<SlashCommand> choices;

  final int chosen;
  final ValueChanged<SlashCommand> onChoose;
  final ValueChanged<int> onHover;

  static double heightFor(List<SlashCommand> choices) {
    final headings = {for (final choice in choices) choice.style == null}
        .length;
    return Menu.heightOf([
      for (var group = 0; group < headings; group++) const MenuHeading(''),
      for (final choice in choices) MenuRow(label: choice.label),
    ]);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final entries = <MenuEntry>[];
    final entryOf = <SlashCommand, int>{};
    void group(String title, Iterable<SlashCommand> items) {
      if (items.isEmpty) return;
      entries.add(MenuHeading(title));
      for (final choice in items) {
        entryOf[choice] = entries.length;
        entries.add(
          MenuRow(
            key: ValueKey('choice ${choice.label}'),
            icon: choice.icon,
            label: choice.label,
            detail: choice.description,
            trailing: choice.shortcut == null
                ? null
                : Text(
                    choice.shortcut!,
                    style: TextStyle(
                      fontSize: WsMetrics.fsSmall,
                      color: ws.textFaint,
                    ),
                  ),
            onTap: () => onChoose(choice),
          ),
        );
      }
    }

    group('Text', choices.where((choice) => choice.style != null));
    group('Blocks', choices.where((choice) => choice.style == null));
    final choiceAt = {
      for (final MapEntry(:key, :value) in entryOf.entries) value: key,
    };
    return Menu(
      key: const Key('slash commands'),
      width: 300,
      entries: entries,
      highlight: chosen < choices.length ? entryOf[choices[chosen]] ?? 0 : 0,
      onHighlight: (at) {
        if (choiceAt[at] case final choice?) onHover(choices.indexOf(choice));
      },
    );
  }
}
