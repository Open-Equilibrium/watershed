import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../rust/api/database.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../menu.dart';
import 'choice_anchor.dart';
import 'lookup.dart';
import 'tab_name.dart';
import 'table_query.dart';

const layouts = [
  (BridgeLayout.table, LucideIcons.table, 'Table'),
  (BridgeLayout.board, LucideIcons.kanban, 'Board'),
  (BridgeLayout.calendar, LucideIcons.calendar, 'Calendar'),
];

IconData layoutIcon(BridgeLayout layout) =>
    layouts.firstWhere((shown) => shown.$1 == layout).$2;

String layoutName(BridgeLayout layout) =>
    layouts.firstWhere((shown) => shown.$1 == layout).$3;

BridgeTab tabOfLayout(BridgeLayout layout) => BridgeTab(
  id: '',
  name: layoutName(layout),
  layout: layout,
  week: false,
  sorts: const [],
  filters: const [],
  folded: const [],
  totals: const [],
);

BridgeTab copiedTab(
  BridgeTab tab, {
  String? name,
  BridgeLayout? layout,
  (String?,)? group,
  (String?,)? date,
  bool? week,
  BridgeGroupUnit? groupUnit,
  (List<String>?,)? cards,
  List<BridgeSort>? sorts,
  List<BridgeFilter>? filters,
  List<BridgeCell>? folded,
}) => BridgeTab(
  id: tab.id,
  name: name ?? tab.name,
  layout: layout ?? tab.layout,
  group: group == null ? tab.group : group.$1,
  date: date == null ? tab.date : date.$1,
  week: week ?? tab.week,
  groupUnit: groupUnit ?? tab.groupUnit,
  cards: cards == null ? tab.cards : cards.$1,
  sorts: sorts ?? tab.sorts,
  filters: filters ?? tab.filters,
  folded: folded ?? tab.folded,
  totals: tab.totals,
);

bool sameGroup(BridgeCell a, BridgeCell b) =>
    a.kind == b.kind && a.text == b.text && a.checked == b.checked;

bool sameSetup(BridgeTab a, BridgeTab b) =>
    a.id == b.id &&
    a.layout == b.layout &&
    a.group == b.group &&
    a.date == b.date &&
    a.week == b.week &&
    a.groupUnit == b.groupUnit &&
    listEquals(a.sorts, b.sorts) &&
    sameFilters(a.filters, b.filters) &&
    a.folded.length == b.folded.length &&
    [for (final (at, cell) in a.folded.indexed) sameGroup(cell, b.folded[at])]
        .every((same) => same);

class TabStrip extends StatefulWidget {
  const TabStrip({
    super.key,
    required this.tabs,
    required this.active,
    required this.onSelect,
    required this.onAdd,
    required this.onRename,
    required this.onLayout,
    required this.onDuplicate,
    required this.onDelete,
    required this.onMove,
  });

  final List<BridgeTab> tabs;
  final String active;
  final ValueChanged<String> onSelect;
  final ValueChanged<BridgeLayout> onAdd;
  final void Function(String tab, String name) onRename;
  final void Function(String tab, BridgeLayout layout) onLayout;
  final ValueChanged<String> onDuplicate;
  final ValueChanged<String> onDelete;
  final void Function(String tab, String? after) onMove;

  @override
  State<TabStrip> createState() => _TabStripState();
}

class _TabStripState extends State<TabStrip> with TabName<TabStrip> {
  @override
  String get focusLabel => 'Tab name';

  @override
  void rename(String id, String name) {
    final tab = widget.tabs.byId(id);
    if (tab != null && name != tab.name) widget.onRename(id, name);
  }

  Widget _menu(BridgeTab tab, VoidCallback close) => queryMenu([
    queryChoice(
      close,
      LucideIcons.pencil,
      'Rename',
      () => startRename(tab.id, tab.name),
    ),
    const MenuHeading('Layout'),
    for (final (layout, icon, name) in layouts)
      queryChoice(close, icon, name, () {
        if (tab.layout != layout) widget.onLayout(tab.id, layout);
      }, checked: tab.layout == layout),
    const MenuDivider(),
    queryChoice(
      close,
      LucideIcons.copy,
      'Duplicate tab',
      () => widget.onDuplicate(tab.id),
    ),
    if (widget.tabs.length > 1)
      queryChoice(
        close,
        LucideIcons.trash,
        'Delete tab',
        () => widget.onDelete(tab.id),
      ),
  ]);

  Widget _tab(BridgeTab tab) {
    final ws = context.ws;
    final on = tab.id == widget.active;
    final label = renaming == tab.id
        ? nameEditor(const Key('tab name'), uiStyle(ws.text))
        : Text(
            tab.name,
            style: uiStyle(
              on ? ws.text : ws.textMuted,
              on ? WsMetrics.fwMedium : null,
            ),
          );
    return QueryAnchor(
      anchor: (toggle, open) {
        final shown = Container(
          height: 32,
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
          decoration: BoxDecoration(
            color: open ? ws.hover : null,
            border: Border(
              bottom: BorderSide(
                color: on ? ws.text : Colors.transparent,
                width: 2,
              ),
            ),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(layoutIcon(tab.layout), size: 14, color: ws.textMuted),
              const SizedBox(width: WsMetrics.space2),
              label,
            ],
          ),
        );
        return movable(
          tab.id,
          ids: () => [for (final tab in widget.tabs) tab.id],
          onMove: widget.onMove,
          shown: shown,
          child: Semantics(
            button: true,
            selected: on,
            label: '${tab.name} tab',
            child: GestureDetector(
              key: Key('tab ${tab.id}'),
              behavior: HitTestBehavior.opaque,
              onTap: () =>
                  press(tab.id, on, () => widget.onSelect(tab.id), toggle),
              onSecondaryTap: () {
                if (!on) widget.onSelect(tab.id);
                toggle();
              },
              child: shown,
            ),
          ),
        );
      },
      menu: (close) => _menu(tab, close),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      height: 34,
      decoration: ruledBox(ws),
      alignment: Alignment.bottomLeft,
      child: SingleChildScrollView(
        scrollDirection: Axis.horizontal,
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.end,
          children: [
            for (final tab in widget.tabs) _tab(tab),
            QueryAnchor(
              anchor: (toggle, open) => Semantics(
                button: true,
                label: 'New tab',
                child: GestureDetector(
                  key: const Key('add tab'),
                  behavior: HitTestBehavior.opaque,
                  onTap: toggle,
                  child: Container(
                    height: 32,
                    padding: const EdgeInsets.symmetric(
                      horizontal: WsMetrics.space2,
                    ),
                    color: open ? ws.hover : null,
                    child: Icon(
                      LucideIcons.plus,
                      size: 14,
                      color: ws.textFaint,
                    ),
                  ),
                ),
              ),
              menu: (close) => queryMenu([
                const MenuHeading('New tab'),
                for (final (layout, icon, name) in layouts)
                  queryChoice(close, icon, name, () => widget.onAdd(layout)),
              ]),
            ),
          ],
        ),
      ),
    );
  }
}
