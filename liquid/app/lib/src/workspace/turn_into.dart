import 'package:flutter/widgets.dart';

import '../menu.dart';
import '../rust/third_party/liquid_core.dart';
import '../spelling/spelling.dart' show Choices;
import 'page_views.dart';
import 'slash_commands.dart';
import 'workspace_state.dart';

MenuRow turnMenu(
  ValueChanged<VoidCallback> choose, {
  IconData? icon,
  required bool Function(SlashCommand kind) current,
  required String? Function(SlashCommand kind) refused,
  required ValueChanged<SlashCommand> onTurn,
}) => MenuRow.submenu(
  label: 'Turn into',
  icon: icon,
  submenu: [
    for (final kind in slashCommands)
      if (kind.turn != null)
        MenuRow(
          label: kind.label,
          icon: kind.icon,
          checked: current(kind),
          disabledReason: refused(kind),
          onTap: refused(kind) != null
              ? null
              : () => choose(() => current(kind) ? null : onTurn(kind)),
        ),
  ],
);

String losesBy(SlashCommand kind) => kind.style == null
    ? 'Would lose styling, links, nesting or done tasks'
    : 'Would lose which tasks are done';

Future<Choices?> turnInto(
  PageViews views,
  String view, {
  IconData? icon,
  bool caret = false,
}) async {
  final ends = views.inRange(view) ? views.rangeEnds() : null;
  final first = views.indexOf(ends?.first ?? view);
  final last = views.indexOf(ends?.last ?? view);
  if (first == null || last == null) return null;
  final run = [for (var at = first; at <= last; at++) ?views.peek(at)];
  if (run.length <= last - first ||
      !run.every(
        (shown) => switch (shown.kind) {
          .section || .code || .math => true,
          _ => false,
        },
      )) {
    return null;
  }
  final ids = [for (final shown in run) shown.id];
  final blocks = [for (final shown in run) shown.block];
  final Map<BlockTurn, bool> offered;
  try {
    await Future.wait(blocks.map(views.settle));
    offered = {
      for (final (turn, current) in await views.state.workspace.blockTurns(
        page: views.page,
        views: ids,
      ))
        turn: current,
    };
  } on Object catch (error) {
    if (!views.closed) views.state.readFailed(error);
    return null;
  }
  Future<void> apply(SlashCommand kind) async {
    if (views.closed) return;
    views.blockRange.value = null;
    await views.write(
      mutation(.turnBlocks, page: views.page, views: ids, turn: kind.turn),
      blocks,
    );
    final became = kind.block ?? .section;
    if (caret && became != run.first.kind) {
      views.seekTo(Caret(ids.first, 0, kind: became));
    }
  }

  return (choose) => [
    turnMenu(
      choose,
      icon: icon,
      current: (kind) => offered[kind.turn] ?? false,
      refused: (kind) => offered.containsKey(kind.turn) ? null : losesBy(kind),
      onTurn: (kind) => apply(kind).ignore(),
    ),
  ];
}

extension on SlashCommand {
  BlockTurn? get turn => switch (block) {
    .code => .code,
    .math => .math,
    _ => callout ? .callout : BlockTurn.values.asNameMap()[style?.name],
  };
}
