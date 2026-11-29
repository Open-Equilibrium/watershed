import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'explorer.dart' show untitled;
import 'table_tabs.dart';
import 'workspace_state.dart';

typedef ExistingView = ({String table, String title, List<BridgeTab> tabs});

String _named(String name) => name.isEmpty ? untitled : name;

Future<ExistingView?> pickExistingTable(
  BuildContext context,
  WorkspaceState state,
) async {
  final tables = state.tables.value;
  if (tables.isEmpty) {
    state.report('There is no Table yet; choose Table to make one.');
    return null;
  }
  final table = await showDialog<BridgeTable>(
    context: context,
    builder: (_) => _ChooseTable(tables: tables),
  );
  if (table == null || !context.mounted) return null;
  final shown = (await state.read(
    query(BridgeQueryKind.tableViews, block: table.id),
  )).shown;
  if (!context.mounted) return null;
  final pages = {
    for (final area in state.areas.value)
      for (final page in state.pages(area.id).value) page.id: page.title,
  };
  final tabs = await showDialog<List<BridgeTab>>(
    context: context,
    builder: (_) => _AddView(
      name: table.name,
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
  return (table: table.id, title: table.name, tabs: tabs);
}

class _ChooseTable extends StatelessWidget {
  const _ChooseTable({required this.tables});

  final List<BridgeTable> tables;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return ActionDialog(
      title: 'Add a View of a Table',
      actions: const [],
      dismiss: 'Cancel',
      children: [
        ChoiceList(
          count: tables.length,
          onChoose: (index) => Navigator.of(context).pop(tables[index]),
          itemBuilder: (context, index, chosen) {
            final table = tables[index];
            return MergeSemantics(
              child: Semantics(
                key: Key('table ${table.id}'),
                label: _named(table.name),
                button: true,
                selected: chosen,
                child: Container(
                  height: 32,
                  padding: const EdgeInsets.symmetric(
                    horizontal: WsMetrics.space2,
                  ),
                  child: Row(
                    children: [
                      Icon(LucideIcons.table, size: 14, color: ws.textFaint),
                      const SizedBox(width: WsMetrics.space3),
                      Expanded(
                        child: Text(
                          _named(table.name),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: WsMetrics.fsUi,
                            color: ws.text,
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            );
          },
        ),
      ],
    );
  }
}

class ChoiceList extends StatefulWidget {
  const ChoiceList({
    super.key,
    required this.count,
    required this.itemBuilder,
    required this.onChoose,
  });

  final int count;
  final Widget Function(BuildContext context, int index, bool chosen)
  itemBuilder;
  final ValueChanged<int> onChoose;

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
      if (mounted) _focus.requestFocus();
    });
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
          for (var index = 0; index < widget.count; index++)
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
      ),
    );
  }
}

typedef _Offered = ({String title, String detail, List<BridgeTab> tabs});

class _AddView extends StatefulWidget {
  const _AddView({required this.name, required this.views});

  final String name;
  final List<_Offered> views;

  @override
  State<_AddView> createState() => _AddViewState();
}

class _AddViewState extends State<_AddView> {
  int? _copied;
  var _layout = BridgeLayout.table;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    Widget option(int? index, Widget child) {
      final on = _copied == index;
      return InkWell(
        key: Key('setup ${index ?? 'none'}'),
        borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
        onTap: () => setState(() => _copied = index),
        child: Container(
          constraints: const BoxConstraints(minHeight: 32),
          padding: const EdgeInsets.symmetric(
            horizontal: WsMetrics.space2,
            vertical: WsMetrics.space1,
          ),
          decoration: BoxDecoration(
            color: on ? ws.hover : null,
            borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
          ),
          child: Row(
            children: [
              Icon(
                on ? LucideIcons.circleDot : LucideIcons.circle,
                size: 14,
                color: on ? ws.accent : ws.textFaint,
              ),
              const SizedBox(width: WsMetrics.space3),
              Expanded(child: child),
            ],
          ),
        ),
      );
    }

    Text text(String text, {bool faint = false}) => Text(
      text,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: TextStyle(
        fontSize: faint ? WsMetrics.fsSmall : WsMetrics.fsCompact,
        color: faint ? ws.textFaint : ws.text,
      ),
    );

    final layoutChoice = Row(
      children: [
        for (final (layout, icon, name) in layouts)
          Padding(
            padding: const EdgeInsets.only(right: WsMetrics.space1),
            child: InkWell(
              key: Key('layout $name'),
              borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
              onTap: () => setState(() {
                _copied = null;
                _layout = layout;
              }),
              child: Container(
                height: 26,
                padding: const EdgeInsets.symmetric(
                  horizontal: WsMetrics.space2,
                ),
                decoration: BoxDecoration(
                  color: _layout == layout ? ws.surface : null,
                  border: Border.all(
                    color: _layout == layout ? ws.borderStrong : ws.border,
                  ),
                  borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
                ),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Icon(icon, size: 13, color: ws.textMuted),
                    const SizedBox(width: WsMetrics.space1),
                    text(name),
                  ],
                ),
              ),
            ),
          ),
      ],
    );

    return ActionDialog(
      title: 'Add a View of “${_named(widget.name)}”',
      actions: [
        PrimaryButton(
          label: 'Add View',
          onPressed: () => Navigator.of(context).pop(switch (_copied) {
            final index? => widget.views[index].tabs,
            null => [tabOfLayout(_layout)],
          }),
        ),
      ],
      children: [
        Container(
          padding: const EdgeInsets.all(WsMetrics.space1),
          decoration: BoxDecoration(
            color: ws.subtle,
            borderRadius: BorderRadius.circular(WsMetrics.radiusLg),
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              option(
                null,
                Padding(
                  padding: const EdgeInsets.symmetric(
                    vertical: WsMetrics.space1,
                  ),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      text('Start with one tab'),
                      const SizedBox(height: WsMetrics.space2),
                      layoutChoice,
                    ],
                  ),
                ),
              ),
              if (widget.views.isNotEmpty)
                Padding(
                  padding: const EdgeInsets.fromLTRB(
                    WsMetrics.space2,
                    WsMetrics.space2,
                    WsMetrics.space2,
                    WsMetrics.space1,
                  ),
                  child: text('Or copy the tabs of', faint: true),
                ),
              for (final (index, view) in widget.views.indexed)
                option(
                  index,
                  Row(
                    children: [
                      Expanded(child: text(view.title)),
                      const SizedBox(width: WsMetrics.space3),
                      text(view.detail, faint: true),
                    ],
                  ),
                ),
            ],
          ),
        ),
      ],
    );
  }
}
