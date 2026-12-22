import 'package:flutter/material.dart';

import '../menu.dart';
import '../rust/api/database.dart';
import '../rust/api/templates.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import 'section/section_editor.dart' show codeShortcut, shortcuts;

@immutable
class SlashCommand {
  const SlashCommand(
    this.label,
    this.icon, {
    this.style,
    this.block,
    this.description,
    this.layout = BridgeLayout.table,
    this.template,
    this.formula = false,
    this.also = const [],
  });

  final String? template;

  final BridgeLayout layout;

  final String label;
  final IconData icon;
  final BridgeTextStyle? style;

  final BridgeBlockKind? block;

  final bool formula;

  final String? description;

  final List<String> also;

  String? get shortcut => block == BridgeBlockKind.code
      ? codeShortcut
      : shortcuts.entries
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
    'App',
    LucideIcons.appWindow,
    block: BridgeBlockKind.app,
    description: 'An existing App',
  ),
  SlashCommand(
    'Conversation',
    LucideIcons.messagesSquare,
    block: BridgeBlockKind.conversation,
    description: 'An agent thread',
    also: ['chat', 'messages', 'mail', 'thread'],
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
    'Inline calculation',
    LucideIcons.functionSquare,
    formula: true,
    description: 'A value computed inside the text',
  ),
  SlashCommand(
    'Whiteboard',
    LucideIcons.presentation,
    block: BridgeBlockKind.whiteboard,
    description: 'Draw, and place shapes and text',
  ),
];

const drawCommand = SlashCommand(
  'Draw',
  LucideIcons.pen,
  block: BridgeBlockKind.whiteboard,
  description: 'Draw with the pen on a Whiteboard',
);

List<SlashCommand> slashCommandsFor(
  String query, {
  List<BridgeTemplateEntry> templates = const [],
  bool blank = false,
}) {
  final typed = query.toLowerCase();
  bool named(SlashCommand choice) => choice.label.toLowerCase().contains(typed);
  final choices = [
    ...slashCommands,
    if (blank) drawCommand,
    for (final template in templates)
      SlashCommand(
        template.title.isEmpty ? 'Untitled' : template.title,
        LucideIcons.filePlus,
        description: 'Template',
        template: template.id,
      ),
  ];
  return [
    ...choices.where(named),
    for (final choice in choices)
      if (!named(choice) && choice.also.any((word) => word.startsWith(typed)))
        choice,
  ];
}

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
    final before = <int, MenuEntry>{};
    for (final (index, choice) in choices.indexed) {
      if (index == 0 ||
          (choices[index - 1].style == null) != (choice.style == null)) {
        before[index] = MenuHeading(choice.style == null ? 'Blocks' : 'Text');
      }
    }
    return KeyedSubtree(
      key: const Key('slash commands'),
      child:
          Picker(
            count: choices.length,
            chosen: chosen,
            onChoose: onHover,
            onTake: (index) => onChoose(choices[index]),
            before: before,
            width: 300,
          ).menu((index, take) {
            final choice = choices[index];
            return MenuRow(
              key: ValueKey('choice ${choice.label}'),
              icon: choice.icon,
              label: choice.label,
              detail: choice.description,
              trailing: choice.shortcut == null
                  ? null
                  : Text(choice.shortcut!, style: smallStyle(ws.textFaint)),
              onTap: take,
            );
          }, framed: true),
    );
  }
}
