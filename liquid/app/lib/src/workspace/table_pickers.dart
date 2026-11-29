import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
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

/// A new Table ([table] is null) or a View of [table], with the tabs it gets.
typedef TableChoice = ({BridgeTable? table, List<BridgeTab> tabs});

typedef _Offered = ({String title, String detail, List<BridgeTab> tabs});

String _named(String name) => name.isEmpty ? untitled : name;

/// Picks what a Table command of [layout] adds; null when dismissed.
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

/// Picks the Table a View changes to, the one it has marked; null when dismissed.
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
                              size: 14,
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
                      itemBuilder: (context, index, chosen) => _TableRow(
                        table: rows[index],
                        chosen: chosen,
                        current:
                            widget.current != null &&
                            rows[index]?.id == widget.current,
                      ),
                    ),
                  ),
                ),
                Divider(height: WsMetrics.space3, color: ws.border),
                Text(
                  '↑↓ · ⏎ · esc',
                  style: TextStyle(
                    fontSize: WsMetrics.fsSmall,
                    color: ws.textFaint,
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
  const _TableRow({
    required this.table,
    required this.chosen,
    required this.current,
  });

  final BridgeTable? table;
  final bool chosen;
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
        selected: chosen,
        child: Container(
          height: 32,
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
          child: Row(
            children: [
              table == null
                  ? Icon(LucideIcons.plus, size: 14, color: ws.textFaint)
                  : PageIcon(
                      table.icon,
                      fallback: LucideIcons.table,
                      size: 14,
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
                Icon(LucideIcons.check, size: 14, color: ws.textMuted),
            ],
          ),
        ),
      ),
    );
  }
}

class ChoiceList extends StatefulWidget {
  const ChoiceList({
    super.key,
    required this.count,
    required this.itemBuilder,
    required this.onChoose,
    this.headings = const {},
    this.header,
  });

  final int count;
  final Widget Function(BuildContext context, int index, bool chosen)
  itemBuilder;
  final ValueChanged<int> onChoose;

  /// Headings shown above the rows at these indexes.
  final Map<int, String> headings;

  /// A field above the rows, which then keeps the keyboard; ↑↓ and ⏎ still choose.
  final Widget? header;

  @override
  State<ChoiceList> createState() => _ChoiceListState();
}

class _ChoiceListState extends State<ChoiceList> {
  final _focus = FocusNode(debugLabel: 'Choices');
  final _rows = <GlobalKey>[];
  var _chosen = 0;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && widget.header == null) _focus.requestFocus();
    });
  }

  @override
  void didUpdateWidget(ChoiceList old) {
    super.didUpdateWidget(old);
    if (widget.count != old.count) _chosen = 0;
  }

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  void _move(int by) {
    if (widget.count == 0) return;
    setState(() => _chosen = (_chosen + by) % widget.count);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final row = _rows[_chosen].currentContext;
      if (mounted && row != null) unawaited(Scrollable.ensureVisible(row));
    });
  }

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    if (event is KeyUpEvent) return KeyEventResult.ignored;
    switch (event.logicalKey) {
      case LogicalKeyboardKey.arrowDown:
        _move(1);
      case LogicalKeyboardKey.arrowUp:
        _move(-1);
      case LogicalKeyboardKey.enter || LogicalKeyboardKey.numpadEnter:
        if (event is! KeyRepeatEvent && widget.count > 0) {
          widget.onChoose(_chosen);
        }
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    while (_rows.length < widget.count) {
      _rows.add(GlobalKey());
    }
    return Focus(
      focusNode: _focus,
      onKeyEvent: _key,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          ?widget.header,
          for (var index = 0; index < widget.count; index++) ...[
            if (widget.headings[index] case final heading?)
              Padding(
                padding: const EdgeInsets.fromLTRB(
                  WsMetrics.space2,
                  WsMetrics.space2,
                  WsMetrics.space2,
                  WsMetrics.space1,
                ),
                child: Text(
                  heading,
                  style: TextStyle(
                    fontSize: WsMetrics.fsSmall,
                    color: ws.textFaint,
                  ),
                ),
              ),
            MouseRegion(
              key: _rows[index],
              onEnter: (_) => setState(() => _chosen = index),
              child: GestureDetector(
                behavior: HitTestBehavior.opaque,
                onTap: () => widget.onChoose(index),
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    color: index == _chosen ? ws.hover : null,
                    borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
                  ),
                  child: widget.itemBuilder(context, index, index == _chosen),
                ),
              ),
            ),
          ],
        ],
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
            height: 32,
            padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
            decoration: BoxDecoration(
              color: chosen ? ws.hover : null,
              borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
            ),
            child: index == 0
                ? text('Start with one ${layoutName(layout)} tab')
                : Row(
                    children: [
                      PageIcon(
                        table.icon,
                        fallback: LucideIcons.table,
                        size: 14,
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
