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
import 'explorer.dart' show untitled;
import 'page_icon.dart';
import 'table_tabs.dart';
import 'workspace_state.dart';

typedef TableChoice = ({
  BridgeTable? table,
  List<BridgeTab> tabs,
  Object? request,
});

typedef _Offered = ({String title, String detail, List<BridgeTab> tabs});

String _named(String name) => name.isEmpty ? untitled : name;

Future<TableChoice?> pickTable(
  BuildContext context,
  WorkspaceState state,
  BridgeLayout layout, {
  Object? request,
  required Object Function() beginRequest,
}) async {
  final choice = await _choose(
    context,
    state,
    newTable: true,
    request: request,
    beginRequest: beginRequest,
  );
  if (choice == null || !context.mounted) return null;
  final table = choice.item;
  if (table == null) {
    return (table: null, tabs: const <BridgeTab>[], request: choice.request);
  }
  final shown = (await state.read(
    query(BridgeQueryKind.tableViews, block: table.id),
  )).shown;
  if (!context.mounted) return null;
  if (shown.isEmpty || !requestIsCurrent(choice.request)) {
    return (table: table, tabs: [tabOfLayout(layout)], request: choice.request);
  }
  final pages = {
    for (final area in state.areas.value)
      for (final page in state.pages(area.id).value) page.id: page.title,
  };
  final offered = await showDialog<({List<BridgeTab> tabs, Object? request})>(
    context: context,
    builder: (_) => _AddView(
      table: table,
      layout: layout,
      beginRequest: beginRequest,
      views: [
        for (final view in shown)
          (
            title: '${_named(pages[view.page] ?? '')} › ${_named(view.title)}',
            detail: view.tabs.length == 1
                ? '1 tab'
                : '${view.tabs.length} tabs',
            tabs: view.tabs,
          ),
      ],
    ),
  );
  if (offered == null) return null;
  return (table: table, tabs: offered.tabs, request: offered.request);
}

Future<BridgeTable?> pickSourceTable(
  BuildContext context,
  WorkspaceState state,
  String current, {
  Object? request,
}) async => (await _choose(
  context,
  state,
  newTable: false,
  current: current,
  request: request,
))?.item;

Future<Choice<BridgeTable>?> _choose(
  BuildContext context,
  WorkspaceState state, {
  required bool newTable,
  String? current,
  Object? request,
  Object Function()? beginRequest,
}) => chooseOne<BridgeTable>(
  context,
  dialogKey: const Key('table picker'),
  searchKey: const Key('table search'),
  search: 'Search Tables',
  none: 'No Tables yet',
  items: state.tables.value,
  withNew: newTable,
  request: request,
  beginRequest: beginRequest,
  label: (table) => table == null ? 'New Table' : _named(table.name),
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
    required this.beginRequest,
  });

  final BridgeTable table;
  final BridgeLayout layout;
  final List<_Offered> views;
  final Object Function() beginRequest;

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
      title: 'Add a View of “${_named(table.name)}”',
      actions: const [],
      dismiss: 'Cancel',
      children: [
        ChoiceList(
          count: views.length + 1,
          headings: const {1: 'Or copy the tabs of'},
          onChoose: (index) => Navigator.of(context).pop((
            tabs: index == 0 ? [tabOfLayout(layout)] : views[index - 1].tabs,
            request: beginRequest(),
          )),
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
