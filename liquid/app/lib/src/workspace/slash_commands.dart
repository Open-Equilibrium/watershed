import 'package:flutter/material.dart';

import '../menu.dart';
import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import '../rust/third_party/liquid_core.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import 'section/section_editor.dart' show codeShortcut, shortcuts;

@immutable
class const SlashCommand(
  final String label,
  final IconData icon, {
  final BridgeTextStyle? style,
  final BridgeBlockKind? block,
  final String? description,
  final BridgeLayout layout = .table,
  final String? template,
  final bool formula = false,
  final bool callout = false,
  final List<String> also = const [],
}) {
  String? get shortcut => callout
      ? '> [!NOTE]'
      : block == .code
      ? codeShortcut
      : shortcuts.entries
            .where((shortcut) => shortcut.value == style)
            .firstOrNull
            ?.key
            .trimRight();
}

const slashCommands = [
  SlashCommand('Text', LucideIcons.text, style: .paragraph),
  SlashCommand('Heading 1', LucideIcons.heading1, style: .heading1),
  SlashCommand('Heading 2', LucideIcons.heading2, style: .heading2),
  SlashCommand('Heading 3', LucideIcons.heading3, style: .heading3),
  SlashCommand('Bulleted list', LucideIcons.list, style: .bullet),
  SlashCommand('Numbered list', LucideIcons.listOrdered, style: .numbered),
  SlashCommand('To-do list', LucideIcons.squareCheck, style: .todo),
  SlashCommand('Quote', LucideIcons.textQuote, style: .quote),
  SlashCommand('Callout', LucideIcons.info, style: .paragraph, callout: true),
  SlashCommand(
    'Code',
    LucideIcons.code,
    block: .code,
    description: 'Code with syntax colors',
  ),
  SlashCommand(
    'Media',
    LucideIcons.image,
    block: .media,
    description: 'An image or a file',
  ),
  SlashCommand(
    'Table',
    LucideIcons.table,
    block: .database,
    description: 'A new or existing Table',
  ),
  SlashCommand(
    'Board',
    LucideIcons.kanban,
    block: .database,
    description: 'A Table as a Board',
    layout: .board,
  ),
  SlashCommand(
    'Calendar',
    LucideIcons.calendar,
    block: .database,
    description: 'A Table as a Calendar',
    layout: .calendar,
  ),
  SlashCommand(
    'List',
    LucideIcons.list,
    block: .database,
    description: 'A Table as a List',
    layout: .list,
  ),
  SlashCommand(
    'App',
    LucideIcons.appWindow,
    block: .app,
    description: 'An existing App',
  ),
  SlashCommand(
    'Conversation',
    LucideIcons.messagesSquare,
    block: .conversation,
    description: 'An agent thread',
    also: ['chat', 'messages', 'mail', 'thread'],
  ),
  SlashCommand(
    'Embed',
    LucideIcons.globe,
    block: .embed,
    description: 'A web page',
    also: ['web', 'website', 'page', 'browser', 'iframe'],
  ),
  SlashCommand(
    'Math',
    LucideIcons.sigma,
    block: .math,
    description: 'A formula in LaTeX',
  ),
  SlashCommand(
    'Chart',
    LucideIcons.barChart3,
    block: .chart,
    description: 'Draws data from a Table or a calculation',
  ),
  SlashCommand(
    'Calculation',
    LucideIcons.calculator,
    block: .calculation,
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
    block: .whiteboard,
    description: 'Draw, and place shapes and text',
  ),
];

const drawCommand = SlashCommand(
  'Draw',
  LucideIcons.pen,
  block: .whiteboard,
  description: 'Draw with the pen on a Whiteboard',
);

List<SlashCommand> slashCommandsFor(
  String query, {
  List<TemplateEntry> templates = const [],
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

class const SlashCommands({
  super.key,
  required final List<SlashCommand> choices,
  required final int chosen,
  required final ValueChanged<SlashCommand> onChoose,
  required final ValueChanged<int> onHover,
}) extends StatelessWidget {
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
