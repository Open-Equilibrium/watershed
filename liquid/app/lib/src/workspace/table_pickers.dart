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
  var name = '';
  final choice = await pickTableChoice(
    context,
    state,
    page: page,
    onNewName: (typed) => name = typed,
  );
  if (choice == null || !context.mounted) return null;
  final table = choice.item;
  if (table == null) {
    return (table: null, name: name, tabs: const <BridgeTab>[]);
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
          .read(query(.tableViews, block: table.id))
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
  return (table: table, name: table.name, tabs: offered);
}

Future<Choice<BridgeTable>?> pickTableChoice(
  BuildContext context,
  WorkspaceState state, {
  required String page,
  required ValueChanged<String> onNewName,
}) => chooseOne<BridgeTable>(
  context,
  dialogKey: const Key('table picker'),
  searchKey: const Key('table search'),
  search: 'Search Tables',
  none: 'No Tables yet',
  items: state.templates.offered(state.tables.value, page: page),
  withNew: true,
  onNewName: onNewName,
  detail: state.tablePath,
  label: (table) => table == null ? 'New Table' : titled(table.name),
  icon: (table) => table == null
      ? SmallIcon(LucideIcons.plus, context.ws.textFaint)
      : PageIcon(
          table.icon,
          fallback: LucideIcons.table,
          size: WsMetrics.iconSm,
          color: context.ws.textFaint,
        ),
  rowKey: (table) => Key(table == null ? 'new table' : 'table ${table.id}'),
);

class const _AddView({
  required final BridgeTable table,
  required final BridgeLayout layout,
  required final List<_Offered> views,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    void take(List<BridgeTab> tabs) => Navigator.of(context).pop(tabs);
    return ActionDialog(
      title: 'Add a View of “${titled(table.name)}”',
      actions: const [],
      dismiss: 'Cancel',
      children: [
        Menu(
          framed: false,
          fromChecked: true,
          entries: [
            MenuRow(
              label: 'Start with one ${layoutName(layout)} tab',
              onTap: () => take([tabOfLayout(layout)]),
            ),
            if (views.isNotEmpty) const MenuHeading('Or copy the tabs of'),
            for (final (:title, :detail, :tabs) in views)
              MenuRow(
                leading: PageIcon(
                  table.icon,
                  fallback: LucideIcons.table,
                  size: WsMetrics.iconSm,
                  color: context.ws.textFaint,
                ),
                label: title,
                trailing: Text(detail, style: smallStyle(context.ws.textFaint)),
                onTap: () => take(tabs),
              ),
          ],
        ),
      ],
    );
  }
}
