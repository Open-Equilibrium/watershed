import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'chooser.dart';
import 'block_insert.dart';
import 'lookup.dart';
import 'page_icon.dart';
import 'table_tabs.dart';
import 'workspace_state.dart';

typedef _Offered = ({String title, String detail, List<BridgeTab> tabs});

Future<TableChoice?> pickTable(
  BuildContext context,
  WorkspaceState state,
  BridgeLayout layout, {
  required String page,
}) async {
  final choice = await pickTableChoice(
    context,
    state,
    newTable: true,
    page: page,
  );
  if (choice == null || !context.mounted) return null;
  final table = choice.item;
  if (table == null) {
    return (table: null, tabs: const <BridgeTab>[]);
  }
  final pages = {
    for (final area in state.areas.value)
      for (final page in state.pages(area.id).value) page.id: page.title,
  };
  final offered = await showDialog<List<BridgeTab>>(
    context: context,
    builder: (_) => LoadedDialog(
      onError: state.readFailed,
      title: 'Add a View of “${titled(table.name)}”',
      load: state
          .read(query(BridgeQueryKind.tableViews, block: table.id))
          .then((answer) => answer.shown),
      settle: (shown) => shown.isEmpty ? [tabOfLayout(layout)] : null,
      builder: (_, shown) => _AddView(
        table: table,
        layout: layout,
        views: [
          for (final view in shown)
            (
              title:
                  '${titled(pages[view.page] ?? '')} › ${titled(view.title)}',
              detail: view.tabs.length == 1
                  ? '1 tab'
                  : '${view.tabs.length} tabs',
              tabs: view.tabs,
            ),
        ],
      ),
    ),
  );
  if (offered == null) return null;
  return (table: table, tabs: offered);
}

Future<BridgeTable?> pickSourceTable(
  BuildContext context,
  WorkspaceState state,
  String current, {
  required String page,
}) async => (await pickTableChoice(
  context,
  state,
  page: page,
  newTable: false,
  current: current,
))?.item;

Future<Choice<BridgeTable>?> pickTableChoice(
  BuildContext context,
  WorkspaceState state, {
  required bool newTable,
  required String page,
  String? current,
}) => chooseOne<BridgeTable>(
  context,
  dialogKey: const Key('table picker'),
  searchKey: const Key('table search'),
  search: 'Search Tables',
  none: 'No Tables yet',
  items: state.templates.offered(state.tables.value, page: page),
  withNew: newTable,
  label: (table) => table == null ? 'New Table' : titled(table.name),
  icon: (table) => table == null
      ? Icon(
          LucideIcons.plus,
          size: WsMetrics.iconSm,
          color: context.ws.textFaint,
        )
      : PageIcon(
          table.icon,
          fallback: LucideIcons.table,
          size: WsMetrics.iconSm,
          color: context.ws.textFaint,
        ),
  rowKey: (table) => Key(table == null ? 'new table' : 'table ${table.id}'),
  current: current == null ? null : (table) => table?.id == current,
);

class _AddView extends StatelessWidget {
  const _AddView({
    required this.table,
    required this.layout,
    required this.views,
  });

  final BridgeTable table;
  final BridgeLayout layout;
  final List<_Offered> views;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    Widget text(String text, {bool faint = false}) => Text(
      text,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: TextStyle(
        fontSize: faint ? WsMetrics.fsSmall : WsMetrics.fsCompact,
        color: faint ? ws.textFaint : ws.text,
      ),
    );
    return ActionDialog(
      title: 'Add a View of “${titled(table.name)}”',
      actions: const [],
      dismiss: 'Cancel',
      children: [
        ChoiceList(
          count: views.length + 1,
          headings: const {1: 'Or copy the tabs of'},
          onChoose: (index) => Navigator.of(context)
              .pop(index == 0 ? [tabOfLayout(layout)] : views[index - 1].tabs),
          itemBuilder: (context, index, chosen) => Container(
            child: index == 0
                ? text('Start with one ${layoutName(layout)} tab')
                : Row(
                    children: [
                      PageIcon(
                        table.icon,
                        fallback: LucideIcons.table,
                        size: WsMetrics.iconSm,
                        color: ws.textFaint,
                      ),
                      const SizedBox(width: WsMetrics.space3),
                      Expanded(child: text(views[index - 1].title)),
                      const SizedBox(width: WsMetrics.space3),
                      text(views[index - 1].detail, faint: true),
                    ],
                  ),
          ),
        ),
      ],
    );
  }
}
