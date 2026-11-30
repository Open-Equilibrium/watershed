import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import '../shortcuts/keymap.dart' show escapeKey;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'explorer.dart' show untitled;
import 'page_icon.dart';
import 'table_tabs.dart';
import 'workspace_state.dart';

typedef TableChoice = ({BridgeTable? table, List<BridgeTab> tabs});

typedef _Offered = ({String title, String detail, List<BridgeTab> tabs});

String _named(String name) => name.isEmpty ? untitled : name;

Future<TableChoice?> pickTable(
  BuildContext context,
  WorkspaceState state,
  BridgeLayout layout,
) async {
  final choice = await _choose(context, state, newTable: true);
  if (choice == null || !context.mounted) return null;
  final table = choice.table;
  if (table == null) return (table: null, tabs: const <BridgeTab>[]);
  final shown = (await state.read(
    query(BridgeQueryKind.tableViews, block: table.id),
  )).shown;
  if (!context.mounted) return null;
  if (shown.isEmpty) return (table: table, tabs: [tabOfLayout(layout)]);
  final pages = {
    for (final area in state.areas.value)
      for (final page in state.pages(area.id).value) page.id: page.title,
  };
  final tabs = await showDialog<List<BridgeTab>>(
    context: context,
    builder: (_) => _AddView(
      table: table,
      layout: layout,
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
  if (tabs == null) return null;
  return (table: table, tabs: tabs);
}

Future<BridgeTable?> pickSourceTable(
  BuildContext context,
  WorkspaceState state,
  String current,
) async =>
    (await _choose(context, state, newTable: false, current: current))?.table;

Future<({BridgeTable? table})?> _choose(
  BuildContext context,
  WorkspaceState state, {
  required bool newTable,
  String? current,
}) => showDialog<({BridgeTable? table})>(
  context: context,
  barrierColor: context.ws.scrim,
  builder: (_) => _ChooseTable(
    tables: state.tables.value,
    newTable: newTable,
    current: current,
  ),
);

class _ChooseTable extends StatefulWidget {
  const _ChooseTable({
    required this.tables,
    required this.newTable,
    this.current,
  });

  final List<BridgeTable> tables;
  final bool newTable;
  final String? current;

  @override
  State<_ChooseTable> createState() => _ChooseTableState();
}

class _ChooseTableState extends State<_ChooseTable> {
  var _query = '';

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final typed = _query.trim().toLowerCase();
    final found = [
      for (final table in widget.tables)
        if (_named(table.name).toLowerCase().contains(typed)) table,
    ];
    final rows = <BridgeTable?>[if (widget.newTable) null, ...found];
    return CallbackShortcuts(
      bindings: {escapeKey: () => Navigator.of(context).pop()},
      child: Dialog(
        key: const Key('table picker'),
        backgroundColor: ws.surface,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(WsMetrics.radiusXl),
        ),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 360),
          child: Padding(
            padding: const EdgeInsets.all(WsMetrics.space2),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Flexible(
                  child: SingleChildScrollView(
                    child: ChoiceList(
                      count: rows.length,
                      headings: {
                        if (found.isNotEmpty)
                          (widget.newTable ? 1 : 0): 'Existing',
                      },
                      header: Padding(
                        padding: const EdgeInsets.only(
                          bottom: WsMetrics.space2,
                        ),
                        child: TextField(
                          key: const Key('table search'),
                          autofocus: true,
                          onChanged: (text) => setState(() => _query = text),
                          style: const TextStyle(fontSize: WsMetrics.fsCompact),
                          decoration: InputDecoration(
                            isDense: true,
                            hintText: 'Search Tables',
                            prefixIcon: Icon(
                              LucideIcons.search,
                              size: WsMetrics.iconSm,
                              color: ws.textFaint,
                            ),
                            prefixIconConstraints: const BoxConstraints(
                              minWidth: 28,
                            ),
                            border: OutlineInputBorder(
                              borderRadius: BorderRadius.circular(
                                WsMetrics.radiusMd,
                              ),
                            ),
                          ),
                        ),
                      ),
                      onChoose: (index) =>
                          Navigator.of(context).pop((table: rows[index])),
                      itemBuilder: (context, index, _) => _TableRow(
                        table: rows[index],
                        current:
                            widget.current != null &&
                            rows[index]?.id == widget.current,
                      ),
                    ),
                  ),
                ),
                if (found.isEmpty)
                  Padding(
                    padding: const EdgeInsets.all(WsMetrics.space2),
                    child: Text(
                      widget.tables.isEmpty ? 'No Tables yet' : 'No results',
                      style: TextStyle(
                        fontSize: WsMetrics.fsSmall,
                        color: ws.textFaint,
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class _TableRow extends StatelessWidget {
  const _TableRow({required this.table, required this.current});

  final BridgeTable? table;
  final bool current;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final table = this.table;
    final label = table == null ? 'New Table' : _named(table.name);
    return MergeSemantics(
      child: Semantics(
        key: Key(table == null ? 'new table' : 'table ${table.id}'),
        label: label,
        button: true,
        selected: current,
        child: Row(
          children: [
            table == null
                ? Icon(
                    LucideIcons.plus,
                    size: WsMetrics.iconSm,
                    color: ws.textFaint,
                  )
                : PageIcon(
                    table.icon,
                    fallback: LucideIcons.table,
                    size: WsMetrics.iconSm,
                    color: ws.textFaint,
                  ),
            const SizedBox(width: WsMetrics.space3),
            Expanded(
              child: Text(
                label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: WsMetrics.fsUi, color: ws.text),
              ),
            ),
            if (current)
              Icon(
                LucideIcons.check,
                size: WsMetrics.iconSm,
                color: ws.textMuted,
              ),
          ],
        ),
      ),
    );
  }
}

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
      title: 'Add a View of “${_named(table.name)}”',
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
